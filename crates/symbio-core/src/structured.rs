//! Typed operators over the shared SEG. Exact algorithms are deliberately bounded.
use crate::{
    Error, Result,
    algebra::{self, Assumptions},
    graph::{Graph, Id, Node, Rational, VectorOperand},
    model::Domain,
};
use num_traits::{Signed, ToPrimitive, Zero};
use std::collections::{BTreeMap, HashMap};
mod matrix;
pub(crate) use matrix::matrix_dimension;
pub use matrix::{matrix_binary, matrix_call};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Scalar,
    Matrix(usize, usize),
    Relation,
    Solutions,
    RootIntervals,
}

pub fn shape(g: &Graph, root: Id) -> Result<Shape> {
    fn go(g: &Graph, id: Id, memo: &mut HashMap<Id, Shape>, depth: usize) -> Result<Shape> {
        if depth > 96 {
            return Err(Error::Limit);
        }
        if let Some(s) = memo.get(&id) {
            return Ok(*s);
        }
        let n = g
            .nodes
            .get(id)
            .ok_or_else(|| Error::Invalid("node".into()))?;
        let mut shapes = Vec::new();
        for c in n.children() {
            shapes.push(go(g, c, memo, depth + 1)?);
        }
        let scalar = || {
            if shapes.iter().all(|s| *s == Shape::Scalar) {
                Ok(Shape::Scalar)
            } else {
                Err(Error::Domain("scalar expression required".into()))
            }
        };
        let result = match n {
            Node::Number(_) | Node::Symbol(_) | Node::Reference(_) | Node::Constant(_) => {
                Shape::Scalar
            }
            Node::Matrix {
                rows,
                cols,
                entries,
            } => {
                if *rows == 0
                    || *cols == 0
                    || *rows > 8
                    || *cols > 8
                    || rows.checked_mul(*cols) != Some(entries.len())
                {
                    return Err(Error::Invalid("matrix shape".into()));
                }
                scalar()?;
                Shape::Matrix(*rows, *cols)
            }
            Node::Equation(..) => {
                if shapes[0] != shapes[1] || !matches!(shapes[0], Shape::Scalar | Shape::Matrix(..))
                {
                    return Err(Error::Domain(
                        "equation sides have incompatible types".into(),
                    ));
                }
                Shape::Relation
            }
            Node::RootIntervals(..) => Shape::RootIntervals,
            Node::Solutions { .. } => {
                scalar()?;
                Shape::Solutions
            }
            Node::Add(..) | Node::Sub(..) => {
                if shapes[0] != shapes[1] || !matches!(shapes[0], Shape::Scalar | Shape::Matrix(..))
                {
                    return Err(Error::Domain(
                        "addition requires equal scalar/matrix shapes".into(),
                    ));
                }
                shapes[0]
            }
            Node::Mul(..) => match (shapes[0], shapes[1]) {
                (Shape::Scalar, Shape::Scalar) => Shape::Scalar,
                (Shape::Scalar, m @ Shape::Matrix(..)) | (m @ Shape::Matrix(..), Shape::Scalar) => {
                    m
                }
                (Shape::Matrix(r, k), Shape::Matrix(l, c)) if k == l => Shape::Matrix(r, c),
                _ => {
                    return Err(Error::Domain(
                        "matrix multiplication dimensions do not match".into(),
                    ));
                }
            },
            Node::Div(..) => {
                if shapes[1] != Shape::Scalar
                    || !matches!(shapes[0], Shape::Scalar | Shape::Matrix(..))
                {
                    return Err(Error::Domain(
                        "division requires a scalar denominator".into(),
                    ));
                }
                shapes[0]
            }
            Node::Pow(a, _) => {
                if shapes[1] != Shape::Scalar {
                    return Err(Error::Domain("scalar exponent required".into()));
                }
                match shapes[0] {
                    Shape::Scalar => Shape::Scalar,
                    Shape::Matrix(r, c) if r == c => shape(g, *a)?,
                    _ => {
                        return Err(Error::Domain(
                            "matrix power requires a square matrix".into(),
                        ));
                    }
                }
            }
            Node::DiagonalMatrix(entries) => {
                scalar()?;
                if !(1..=8).contains(&entries.len()) {
                    return Err(Error::Domain(
                        "diagonal matrix requires 1 to 8 entries".into(),
                    ));
                }
                Shape::Matrix(entries.len(), entries.len())
            }
            Node::ConstantMatrix(order, _) | Node::ScalarMatrix(order, _) => {
                scalar()?;
                let order = matrix_dimension(g, *order)?;
                Shape::Matrix(order, order)
            }
            Node::ZeroMatrix(rows, cols) => {
                Shape::Matrix(matrix_dimension(g, *rows)?, matrix_dimension(g, *cols)?)
            }
            Node::MatrixTensor(..) | Node::VectorTensor(..) => {
                let (mut rows, mut cols) = (1, 1);
                for operand in shapes {
                    let Shape::Matrix(height, width) = operand else {
                        return Err(Error::Domain(
                            "matrix tensor requires matrix operands".into(),
                        ));
                    };
                    if matches!(n, Node::VectorTensor(..)) && height != 1 {
                        return Err(Error::Domain("vector tensor requires row vectors".into()));
                    }
                    rows *= height;
                    cols *= width;
                    if rows > 8 || cols > 8 {
                        return Err(Error::Limit);
                    }
                }
                Shape::Matrix(rows, cols)
            }
            Node::OuterProduct(left, right) => {
                scalar()?;
                if !(1..=8).contains(&left.len()) || !(1..=8).contains(&right.len()) {
                    return Err(Error::Domain(
                        "outer product requires vectors of length 1–8".into(),
                    ));
                }
                Shape::Matrix(left.len(), right.len())
            }
            Node::VectorProduct(..) => {
                scalar()?;
                Shape::Matrix(1, 3)
            }
            Node::TensorScalarProduct(left, right) => {
                let (left_shapes, right_shapes) = shapes.split_at(left.children().len());
                for (operand, shapes) in [(left, left_shapes), (right, right_shapes)] {
                    let valid = match operand {
                        VectorOperand::Entries(_) => {
                            shapes.iter().all(|shape| *shape == Shape::Scalar)
                        }
                        VectorOperand::Tensor(_) => {
                            matches!(shapes, [Shape::Matrix(1, _)])
                        }
                    };
                    if !valid {
                        return Err(Error::Domain("scalar product requires vectors".into()));
                    }
                }
                Shape::Scalar
            }
            Node::VectorTensorSize(vector) => match shapes.as_slice() {
                [Shape::Matrix(1, _)] if matches!(&g.nodes[*vector], Node::VectorTensor(..)) => {
                    Shape::Scalar
                }
                _ => return Err(Error::Domain("vector size requires a vector tensor".into())),
            },
            Node::VectorTensorSelector(_, vector) => match shapes.as_slice() {
                [Shape::Scalar, Shape::Matrix(1, _)]
                    if matches!(&g.nodes[*vector], Node::VectorTensor(..)) =>
                {
                    Shape::Scalar
                }
                _ => {
                    return Err(Error::Domain(
                        "vector selector requires a scalar index and a vector tensor".into(),
                    ));
                }
            },
            Node::MatrixSelector(..) => match shapes.as_slice() {
                [Shape::Scalar, Shape::Scalar, Shape::Matrix(..)] => Shape::Scalar,
                _ => {
                    return Err(Error::Domain(
                        "matrix selector requires two indices and a matrix".into(),
                    ));
                }
            },
            Node::Call(f, order) if f == "identity" => {
                let order = matrix_dimension(g, *order)?;
                Shape::Matrix(order, order)
            }
            Node::Call(f, _) => match (f.as_str(), shapes[0]) {
                ("transpose", Shape::Matrix(r, c)) => Shape::Matrix(c, r),
                ("inverse", Shape::Matrix(r, c)) if r == c => Shape::Matrix(r, c),
                ("det" | "trace", Shape::Matrix(r, c)) if r == c => Shape::Scalar,
                ("rank" | "rowcount" | "columncount", Shape::Matrix(..)) => Shape::Scalar,
                (
                    "inverse" | "transpose" | "det" | "trace" | "rank" | "rowcount" | "columncount",
                    _,
                ) => {
                    return Err(Error::Domain(
                        "matrix operator requires a compatible matrix".into(),
                    ));
                }
                (_, Shape::Scalar) => Shape::Scalar,
                _ => {
                    return Err(Error::Domain(
                        "scalar function cannot consume a matrix".into(),
                    ));
                }
            },
            _ => scalar()?,
        };
        memo.insert(id, result);
        Ok(result)
    }
    go(g, root, &mut HashMap::new(), 0)
}

/// Rebuild with children in the same stable order as Node::children().
pub fn rebuild(n: &Node, c: &[Id]) -> Node {
    match n {
        Node::Add(..) => Node::Add(c[0], c[1]),
        Node::Sub(..) => Node::Sub(c[0], c[1]),
        Node::Mul(..) => Node::Mul(c[0], c[1]),
        Node::Div(..) => Node::Div(c[0], c[1]),
        Node::Pow(..) => Node::Pow(c[0], c[1]),
        Node::Equation(..) => Node::Equation(c[0], c[1]),
        Node::Call(f, _) => Node::Call(f.clone(), c[0]),
        Node::DiagonalMatrix(..) => Node::DiagonalMatrix(c.to_vec()),
        Node::ScalarMatrix(..) => Node::ScalarMatrix(c[0], c[1]),
        Node::ConstantMatrix(..) => Node::ConstantMatrix(c[0], c[1]),
        Node::ZeroMatrix(..) => Node::ZeroMatrix(c[0], c[1]),
        Node::MatrixTensor(..) => Node::MatrixTensor(c.to_vec()),
        Node::VectorTensor(..) => Node::VectorTensor(c.to_vec()),
        Node::OuterProduct(left, _) => {
            let (left, right) = c.split_at(left.len());
            Node::OuterProduct(left.to_vec(), right.to_vec())
        }
        Node::VectorProduct(left, _) => {
            let (left, right) = c.split_at(left.len());
            Node::VectorProduct(left.to_vec(), right.to_vec())
        }
        Node::ScalarProduct(left, _) => {
            let (left, right) = c.split_at(left.len());
            Node::ScalarProduct(left.to_vec(), right.to_vec())
        }
        Node::TensorScalarProduct(left, right) => {
            let (left_children, right_children) = c.split_at(left.children().len());
            let rebuild_operand = |operand: &VectorOperand, children: &[Id]| match operand {
                VectorOperand::Entries(_) => VectorOperand::Entries(children.to_vec()),
                VectorOperand::Tensor(_) => VectorOperand::Tensor(children[0]),
            };
            Node::TensorScalarProduct(
                rebuild_operand(left, left_children),
                rebuild_operand(right, right_children),
            )
        }
        Node::VectorTensorSize(..) => Node::VectorTensorSize(c[0]),
        Node::VectorSize(..) => Node::VectorSize(c.to_vec()),
        Node::VectorTensorSelector(..) => Node::VectorTensorSelector(c[0], c[1]),
        Node::VectorSelector(..) => Node::VectorSelector(c[0], c[1..].to_vec()),
        Node::MatrixSelector(..) => Node::MatrixSelector([c[0], c[1], c[2]]),
        Node::Apply(name, _) => Node::Apply(name.clone(), c.to_vec()),
        Node::Matrix { rows, cols, .. } => Node::Matrix {
            rows: *rows,
            cols: *cols,
            entries: c.to_vec(),
        },
        Node::Derivative { variable, .. } => Node::Derivative {
            body: c[0],
            variable: variable.clone(),
        },
        Node::Integral {
            variable, lower, ..
        } => Node::Integral {
            body: c[0],
            variable: variable.clone(),
            lower: lower.map(|_| c[1]),
            upper: lower.map(|_| c[2]),
        },
        Node::Aggregate {
            variable, product, ..
        } => Node::Aggregate {
            body: c[0],
            variable: variable.clone(),
            lower: c[1],
            upper: c[2],
            product: *product,
        },
        Node::RootIntervals(..) => Node::RootIntervals(c.as_chunks::<2>().0.to_vec()),
        Node::Solutions { variable, .. } => Node::Solutions {
            variable: variable.clone(),
            values: c.to_vec(),
        },
        _ => n.clone(),
    }
}

/// Capture-avoiding substitution: a bound dummy is never replaced in its body.
pub fn substitute(g: &mut Graph, id: Id, var: &str, value: Id) -> Result<Id> {
    fn go(g: &mut Graph, id: Id, var: &str, value: Id, depth: usize) -> Result<Id> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        let n = g.nodes[id].clone();
        if matches!(&n,Node::Symbol(s) if s==var) {
            return Ok(value);
        }
        // Reject capture rather than silently changing a nested binder's meaning.
        if let Node::Integral { variable, .. } | Node::Aggregate { variable, .. } = &n
            && variable != var
            && g.symbols(value).contains(variable)
            && g.symbols(id).contains(var)
        {
            return Err(Error::Unsupported(
                "substitution requires alpha-renaming a nested binder".into(),
            ));
        }
        let bound = match &n {
            Node::Integral {
                variable,
                lower: Some(_),
                ..
            }
            | Node::Aggregate { variable, .. } => Some(variable.as_str()),
            _ => None,
        };
        let mut cs = Vec::new();
        for (i, c) in n.children().into_iter().enumerate() {
            cs.push(if i == 0 && bound == Some(var) {
                c
            } else {
                go(g, c, var, value, depth + 1)?
            });
        }
        g.intern(rebuild(&n, &cs))
    }
    go(g, id, var, value, 0)
}

pub fn reduce(g: &mut Graph, id: Id, a: &Assumptions) -> Result<Id> {
    match g.nodes[id].clone() {
        Node::Constant(_) => Ok(id),
        Node::Matrix {
            rows,
            cols,
            entries,
        } => {
            let entries = entries
                .into_iter()
                .map(|e| algebra::simplify(g, e, a))
                .collect::<Result<_>>()?;
            g.intern(Node::Matrix {
                rows,
                cols,
                entries,
            })
        }
        Node::Equation(x, y) => {
            let x = algebra::simplify(g, x, a)?;
            let y = algebra::simplify(g, y, a)?;
            g.intern(Node::Equation(x, y))
        }
        Node::Solutions { .. } | Node::RootIntervals(..) => Ok(id),
        Node::Derivative { body, variable } => {
            let body = algebra::simplify(g, body, a)?;
            algebra::differentiate(g, body, &variable, a)
        }
        Node::Integral {
            body,
            variable,
            lower,
            upper,
        } => {
            let mut local = a.clone();
            local.remove(&variable);
            let body = algebra::simplify(g, body, &local)?;
            if let (Some(l), Some(u)) = (lower, upper) {
                let l = algebra::simplify(g, l, a)?;
                let u = algebra::simplify(g, u, a)?;
                if let Some(result) = reciprocal_power_integral(g, body, &variable, l, u)? {
                    return Ok(result);
                }
                if let Some(result) = linear_factor_integral(g, body, &variable, l, u)? {
                    return Ok(result);
                }
                let primitive = primitive(g, body, &variable, Some([l, u]))?;
                let left = substitute(g, primitive, &variable, l)?;
                let right = substitute(g, primitive, &variable, u)?;
                let result = g.intern(Node::Sub(right, left))?;
                algebra::simplify(g, result, a)
            } else {
                let primitive = primitive(g, body, &variable, None)?;
                algebra::simplify(g, primitive, a)
            }
        }
        Node::Aggregate {
            body,
            variable,
            lower,
            upper,
            product,
        } => {
            let l = algebra::simplify(g, lower, a)?;
            let u = algebra::simplify(g, upper, a)?;
            let integer = |g: &Graph, id| {
                g.value(id)
                    .filter(|v| v.is_integer())
                    .and_then(|v| v.to_i64())
                    .ok_or_else(|| {
                        Error::Unsupported("finite integer sum/product bounds required".into())
                    })
            };
            let (l, u) = (integer(g, l)?, integer(g, u)?);
            if i128::from(u) - i128::from(l) > 255 {
                return Err(Error::Limit);
            }
            let mut result = g.number(if product { 1 } else { 0 })?;
            for i in l..=u {
                let v = g.number(i)?;
                let term = substitute(g, body, &variable, v)?;
                let term = algebra::simplify(g, term, a)?;
                let n = g.intern(if product {
                    Node::Mul(result, term)
                } else {
                    Node::Add(result, term)
                })?;
                result = algebra::simplify(g, n, a)?;
            }
            Ok(result)
        }
        _ => Err(Error::Unsupported("structured operator".into())),
    }
}

// Evaluate c/(a*x+b)^n only when rational endpoints certify that the
// entire integration interval lies on one side of the pole.
fn reciprocal_power_integral(
    g: &mut Graph,
    body: Id,
    variable: &str,
    lower: Id,
    upper: Id,
) -> Result<Option<Id>> {
    let (coefficient, base, exponent, sign) = match g.nodes[body] {
        Node::Div(numerator, denominator) => match g.nodes[denominator] {
            Node::Pow(base, exponent) => (g.value(numerator), base, Some(exponent), 1),
            _ => (g.value(numerator), denominator, None, 1),
        },
        Node::Pow(base, exponent) => (
            Some(Rational::from_integer(1.into())),
            base,
            Some(exponent),
            -1,
        ),
        _ => return Ok(None),
    };
    let power = if let Some(exponent) = exponent {
        let Some(power) = g
            .value(exponent)
            .filter(|power| power.is_integer())
            .and_then(|power| power.to_i32())
            .and_then(|power| power.checked_mul(sign))
            .filter(|power| (1..=32).contains(power))
        else {
            return Ok(None);
        };
        power
    } else {
        1
    };
    let Some(coefficient) = coefficient else {
        return Ok(None);
    };
    let affine = match algebra::polynomial(g, base, variable, 0) {
        Ok(affine) if affine.keys().next_back() == Some(&1) => affine,
        Ok(_) | Err(Error::Unsupported(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let (Some(lower), Some(upper)) = (g.value(lower), g.value(upper)) else {
        return Err(Error::Unsupported(
            "rational bounds required to exclude the pole".into(),
        ));
    };
    let slope = &affine[&1];
    if slope.is_zero() {
        return Ok(None);
    }
    let intercept = affine.get(&0).cloned().unwrap_or_else(Rational::zero);
    let (left, right) = (slope * lower + &intercept, slope * upper + intercept);
    exclude_pole(&left, &right)?;
    if power == 1 {
        return logarithmic_term(g, coefficient / slope, left, right).map(Some);
    }
    let exponent = 1 - power;
    let divisor = slope * Rational::from_integer(exponent.into());
    g.rat(coefficient * (right.pow(exponent) - left.pow(exponent)) / divisor)
        .map(Some)
}

fn exclude_pole(lower: &Rational, upper: &Rational) -> Result<()> {
    if lower.is_zero() || upper.is_zero() || lower.is_positive() != upper.is_positive() {
        return Err(Error::Domain("integration interval contains a pole".into()));
    }
    Ok(())
}

// Same-sign endpoints make upper / lower equal to |upper| / |lower|.
fn logarithmic_term(
    g: &mut Graph,
    coefficient: Rational,
    lower: Rational,
    upper: Rational,
) -> Result<Id> {
    if coefficient.is_zero() || lower == upper {
        return g.number(0);
    }
    let ratio = g.rat(upper / lower)?;
    let logarithm = g.intern(Node::Call("log".into(), ratio))?;
    let factor = g.rat(coefficient)?;
    let product = g.intern(Node::Mul(factor, logarithm))?;
    algebra::simplify(g, product, &Assumptions::new())
}

fn linear_factor_integral(
    g: &mut Graph,
    body: Id,
    variable: &str,
    lower: Id,
    upper: Id,
) -> Result<Option<Id>> {
    let Node::Div(numerator, denominator) = g.nodes[body] else {
        return Ok(None);
    };
    let Node::Mul(first, second) = g.nodes[denominator] else {
        return Ok(None);
    };
    let affine = |id| match algebra::polynomial(g, id, variable, 0) {
        Ok(poly)
            if poly
                .last_key_value()
                .is_some_and(|(degree, slope)| *degree == 1 && !slope.is_zero()) =>
        {
            Ok(Some((
                poly[&1].clone(),
                poly.get(&0).cloned().unwrap_or_else(Rational::zero),
            )))
        }
        Ok(_) | Err(Error::Unsupported(_)) => Ok(None),
        Err(error) => Err(error),
    };
    const MAX_FACTORS: usize = 32;
    let mut factors = Vec::with_capacity(MAX_FACTORS);
    let mut pending = vec![second, first];
    while let Some(factor) = pending.pop() {
        if let Some(coefficients) = affine(factor)? {
            factors.push(coefficients);
        } else if let Node::Mul(left, right) = g.nodes[factor] {
            if factors.len() + pending.len() + 2 > MAX_FACTORS {
                return Ok(None);
            }
            // Visit the factors in source order regardless of grouping.
            pending.extend([right, left]);
        } else {
            return Ok(None);
        }
    }
    let mut poles = Vec::with_capacity(factors.len());
    for (slope, intercept) in &factors {
        let pole = -intercept / slope;
        if poles.contains(&pole) {
            return Ok(None);
        }
        poles.push(pole);
    }
    let mut remainder = match algebra::polynomial(g, numerator, variable, 0) {
        Ok(poly) => poly,
        Err(Error::Unsupported(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let (Some(lower), Some(upper)) = (g.value(lower), g.value(upper)) else {
        return Err(Error::Unsupported(
            "rational bounds required to exclude the poles".into(),
        ));
    };
    let endpoints = poles
        .iter()
        .map(|pole| {
            let values = (&lower - pole, &upper - pole);
            exclude_pole(&values.0, &values.1)?;
            Ok(values)
        })
        .collect::<Result<Vec<_>>>()?;

    // Integrate the polynomial quotient and decompose the proper remainder.
    let denominator = algebra::polynomial(g, denominator, variable, 0)?;
    let (&denominator_degree, leading) = denominator
        .last_key_value()
        .ok_or_else(|| Error::Domain("zero denominator".into()))?;
    let mut polynomial_integral = Rational::zero();
    while let Some((degree, coefficient)) = remainder.pop_last() {
        if degree < denominator_degree {
            remainder.insert(degree, coefficient);
            break;
        }
        let shift = degree - denominator_degree;
        let quotient = coefficient / leading;
        for (power, coefficient) in denominator.range(..denominator_degree) {
            *remainder.entry(shift + power).or_default() -= &quotient * coefficient;
        }
        let exponent = (shift + 1) as i32;
        polynomial_integral += quotient * (upper.pow(exponent) - lower.pow(exponent))
            / Rational::from_integer(exponent.into());
    }
    let mut logs = g.number(0)?;
    for (index, (left, right)) in endpoints.into_iter().enumerate() {
        // At a simple pole r, the coefficient of 1/(x-r) is R(r)/D'(r).
        let pole = &poles[index];
        let value: Rational = remainder
            .iter()
            .map(|(&degree, coefficient)| coefficient * pole.pow(degree as i32))
            .sum();
        let mut derivative = leading.clone();
        for (other_index, other) in poles.iter().enumerate() {
            if index != other_index {
                derivative *= pole - other;
            }
        }
        let term = logarithmic_term(g, value / derivative, left, right)?;
        logs = g.intern(Node::Add(logs, term))?;
    }
    let polynomial = g.rat(polynomial_integral)?;
    let result = g.intern(Node::Add(polynomial, logs))?;
    algebra::simplify(g, result, &Assumptions::new()).map(Some)
}

// Match P(x) F(Q(x)) only when P is exactly a rational multiple of Q'.
fn substitution_product(
    g: &mut Graph,
    polynomial: Id,
    arg: Id,
    var: &str,
    function: &str,
) -> Result<Id> {
    let p = algebra::polynomial(g, polynomial, var, 0)?;
    let q = algebra::polynomial(g, arg, var, 0)?;
    let derivative: BTreeMap<_, _> = q
        .into_iter()
        .filter(|(k, v)| *k > 0 && !v.is_zero())
        .map(|(k, v)| (k - 1, v * Rational::from_integer(k.into())))
        .collect();
    let (key, value) = derivative
        .first_key_value()
        .ok_or_else(|| Error::Unsupported("constant substitution".into()))?;
    let ratio = p.get(key).cloned().unwrap_or_else(Rational::zero) / value;
    if ratio.is_zero()
        || p.len() != derivative.len()
        || !derivative
            .iter()
            .all(|(k, v)| p.get(k).is_some_and(|p| *p == v * &ratio))
    {
        return Err(Error::Unsupported(
            "substitution requires proportional derivative".into(),
        ));
    }
    let coefficient = g.rat(if function == "sin" { -ratio } else { ratio })?;
    let result = g.intern(Node::Call(
        match function {
            "sin" => "cos",
            "cos" => "sin",
            _ => "exp",
        }
        .into(),
        arg,
    ))?;
    g.intern(Node::Mul(coefficient, result))
}
fn primitive(g: &mut Graph, id: Id, var: &str, bounds: Option<[Id; 2]>) -> Result<Id> {
    if let Ok(root) = algebra::integrate(g, id, var) {
        return Ok(root);
    }
    match g.nodes[id].clone() {
        Node::Call(f, arg) if (f == "sqrt" || f == "log") && g.symbols(arg).contains(var) => {
            let affine = algebra::polynomial(g, arg, var, 0)?;
            if affine.keys().next_back() != Some(&1) || affine[&1].is_zero() {
                return Err(Error::Unsupported(
                    "integral requires a rational affine argument".into(),
                ));
            }
            let slope = &affine[&1];
            if let Some(bounds) = bounds {
                // A nonconstant affine function attains its extrema at the endpoints.
                for endpoint in bounds {
                    let value = g.value(endpoint).ok_or_else(|| {
                        Error::Unsupported(
                            "rational integration bounds required to check the real domain".into(),
                        )
                    })?;
                    let argument =
                        slope * value + affine.get(&0).cloned().unwrap_or_else(Rational::zero);
                    if argument.is_negative() || (f == "log" && argument.is_zero()) {
                        return Err(Error::Domain(
                            "integration interval leaves the real domain".into(),
                        ));
                    }
                }
            }
            if f == "sqrt" {
                let coefficient = g.rat(Rational::new(2.into(), 3.into()) / slope)?;
                let product = g.intern(Node::Mul(arg, id))?;
                g.intern(Node::Mul(coefficient, product))
            } else {
                let one = g.number(1)?;
                let factor = g.intern(Node::Sub(id, one))?;
                let product = g.intern(Node::Mul(arg, factor))?;
                let slope = g.rat(slope.clone())?;
                g.intern(Node::Div(product, slope))
            }
        }
        Node::Call(f, arg)
            if ["sin", "cos", "exp"].contains(&f.as_str())
                && algebra::polynomial(g, arg, var, 0)
                    .is_ok_and(|p| p.keys().next_back() == Some(&1)) =>
        {
            let root = g.intern(Node::Call(
                if f == "sin" {
                    "cos"
                } else if f == "cos" {
                    "sin"
                } else {
                    "exp"
                }
                .into(),
                arg,
            ))?;
            let slope = algebra::polynomial(g, arg, var, 0)?[&1].clone();
            if slope.is_zero() {
                return Err(Error::Unsupported("zero affine slope".into()));
            }
            let divisor = g.rat(if f == "sin" { -slope } else { slope })?;
            g.intern(Node::Div(root, divisor))
        }
        Node::Mul(x, y) if g.value(x).is_some() || g.value(y).is_some() => {
            let (constant, body) = if g.value(x).is_some() { (x, y) } else { (y, x) };
            let body = primitive(g, body, var, bounds)?;
            g.intern(Node::Mul(constant, body))
        }
        Node::Div(body, denominator) if g.value(denominator).is_some_and(|v| !v.is_zero()) => {
            let body = primitive(g, body, var, bounds)?;
            g.intern(Node::Div(body, denominator))
        }
        Node::Mul(x, y)
            if matches!(&g.nodes[x], Node::Call(f, _) if f == "exp")
                || matches!(&g.nodes[y], Node::Call(f, _) if f == "exp") =>
        {
            let (exponential, polynomial) = if matches!(&g.nodes[x], Node::Call(f, _) if f == "exp")
            {
                (x, y)
            } else {
                (y, x)
            };
            let Node::Call(_, arg) = g.nodes[exponential] else {
                unreachable!()
            };
            let affine = algebra::polynomial(g, arg, var, 0)?;
            if affine.keys().next_back() != Some(&1) {
                return substitution_product(g, polynomial, arg, var, "exp");
            }
            let slope = &affine[&1];
            if slope.is_zero() {
                return Err(Error::Unsupported("zero exponential slope".into()));
            }
            let p = algebra::polynomial(g, polynomial, var, 0)?;
            let degree = p.keys().next_back().copied().unwrap_or(0);
            let mut q = BTreeMap::new();
            let mut next = Rational::zero();
            for k in (0..=degree).rev() {
                let value = (p.get(&k).cloned().unwrap_or_else(Rational::zero)
                    - Rational::from_integer((k + 1).into()) * &next)
                    / slope;
                if !value.is_zero() {
                    q.insert(k, value.clone());
                }
                next = value;
            }
            let coefficient = algebra::from_polynomial(g, &q, var)?;
            g.intern(Node::Mul(coefficient, exponential))
        }
        Node::Mul(x, y)
            if matches!(&g.nodes[x], Node::Call(f, _) if f == "sin" || f == "cos")
                || matches!(&g.nodes[y], Node::Call(f, _) if f == "sin" || f == "cos") =>
        {
            let (trig, polynomial) = if matches!(&g.nodes[x], Node::Call(f, _) if f == "sin" || f == "cos")
            {
                (x, y)
            } else {
                (y, x)
            };
            let Node::Call(ref f, arg) = g.nodes[trig] else {
                unreachable!()
            };
            let sine = f == "sin";
            let affine = algebra::polynomial(g, arg, var, 0)?;
            if affine.keys().next_back() != Some(&1) {
                return substitution_product(
                    g,
                    polynomial,
                    arg,
                    var,
                    if sine { "sin" } else { "cos" },
                );
            }
            let slope = &affine[&1];
            if slope.is_zero() {
                return Err(Error::Unsupported("zero trigonometric slope".into()));
            }
            let p = algebra::polynomial(g, polynomial, var, 0)?;
            let mut a = BTreeMap::new();
            let mut b = BTreeMap::new();
            let (mut next_a, mut next_b) = (Rational::zero(), Rational::zero());
            for k in (0..=p.keys().next_back().copied().unwrap_or(0)).rev() {
                let weight = Rational::from_integer((k + 1).into());
                let value = p.get(&k).cloned().unwrap_or_else(Rational::zero);
                let ak = ((if sine {
                    Rational::zero()
                } else {
                    value.clone()
                }) - &weight * &next_b)
                    / slope;
                let bk = (&weight * &next_a - if sine { value } else { Rational::zero() }) / slope;
                if !ak.is_zero() {
                    a.insert(k, ak.clone());
                }
                if !bk.is_zero() {
                    b.insert(k, bk.clone());
                }
                (next_a, next_b) = (ak, bk);
            }
            let a = algebra::from_polynomial(g, &a, var)?;
            let b = algebra::from_polynomial(g, &b, var)?;
            let sin = g.intern(Node::Call("sin".into(), arg))?;
            let cos = g.intern(Node::Call("cos".into(), arg))?;
            let left = g.intern(Node::Mul(a, sin))?;
            let right = g.intern(Node::Mul(b, cos))?;
            g.intern(Node::Add(left, right))
        }
        Node::Add(x, y) | Node::Sub(x, y) => {
            let sub = matches!(g.nodes[id], Node::Sub(..));
            let x = primitive(g, x, var, bounds)?;
            let y = primitive(g, y, var, bounds)?;
            g.intern(if sub {
                Node::Sub(x, y)
            } else {
                Node::Add(x, y)
            })
        }
        _ if !g.symbols(id).contains(var) => {
            let x = g.intern(Node::Symbol(var.into()))?;
            g.intern(Node::Mul(id, x))
        }
        _ => Err(Error::Unsupported(
            "integral has no supported exact rule".into(),
        )),
    }
}

pub fn solve(g: &mut Graph, id: Id, var: &str, a: &Assumptions) -> Result<Id> {
    if a.get(var).is_some_and(|a| a.domain == Domain::Complex) {
        return Err(Error::Unsupported(
            "solver currently finds real roots only".into(),
        ));
    }
    let id = algebra::simplify(g, id, a)?;
    let Node::Equation(x, y) = g.nodes[id].clone() else {
        return Err(Error::Unsupported("solve requires an equation".into()));
    };
    let delta = g.intern(Node::Sub(x, y))?;
    let delta = algebra::simplify(g, delta, a)?;
    let p = algebra::polynomial(g, delta, var, 0)?;
    let coefficient = |i| p.get(&i).cloned().unwrap_or_else(Rational::zero);
    let degree = p
        .iter()
        .filter(|(_, v)| !v.is_zero())
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(0);
    let assumption = a.get(var);
    let values = match degree {
        0 if coefficient(0).is_zero()
            && let Some(crate::Assumption {
                domain: Domain::Interval(i),
                nonzero,
                ..
            }) = assumption
            && let Some(point) = i.singleton() =>
        {
            if *nonzero && point.is_zero() {
                Vec::new()
            } else {
                vec![g.rat(point.clone())?]
            }
        }
        0 if coefficient(0).is_zero() => {
            return Err(Error::Unsupported(
                "identity: infinitely many solutions; finite root list unavailable".into(),
            ));
        }
        0 => Vec::new(),
        1 => {
            let root = -coefficient(0) / coefficient(1);
            if assumption.is_none_or(|a| a.accepts_exact(|bound| root.cmp(bound))) {
                vec![g.rat(root)?]
            } else {
                vec![]
            }
        }
        2 => {
            let (aa, b, c) = (coefficient(2), coefficient(1), coefficient(0));
            let d = &b * &b - Rational::from_integer(4.into()) * &aa * c;
            if d.is_negative() {
                Vec::new()
            } else {
                let denominator = Rational::from_integer(2.into()) * aa;
                let discriminant = g.rat(d.clone())?;
                let radical = g.intern(Node::Call("sqrt".into(), discriminant))?;
                let radical = algebra::simplify(g, radical, a)?;
                let minus_b = g.rat(-&b)?;
                let denom = g.rat(denominator.clone())?;
                let mut out = Vec::new();
                for plus in [false, true] {
                    // Compare ±sqrt(d) with b + 2a·bound before dividing by 2a.
                    let compare = |bound: &Rational| {
                        let threshold = &b + &denominator * bound;
                        let order = if plus {
                            if threshold.is_negative() {
                                std::cmp::Ordering::Greater
                            } else {
                                d.cmp(&(&threshold * &threshold))
                            }
                        } else if threshold.is_positive() {
                            std::cmp::Ordering::Less
                        } else {
                            (&threshold * &threshold).cmp(&d)
                        };
                        if denominator.is_negative() {
                            order.reverse()
                        } else {
                            order
                        }
                    };
                    if assumption.is_some_and(|a| !a.accepts_exact(compare)) {
                        continue;
                    }
                    let top = g.intern(if plus {
                        Node::Add(minus_b, radical)
                    } else {
                        Node::Sub(minus_b, radical)
                    })?;
                    let root = g.intern(Node::Div(top, denom))?;
                    let root = algebra::simplify(g, root, a)?;
                    if !out.contains(&root) {
                        out.push(root);
                    }
                }
                out
            }
        }
        _ => return Err(Error::Unsupported("solve: degree at most two".into())),
    };
    g.intern(Node::Solutions {
        variable: var.into(),
        values,
    })
}

pub fn numeric(
    g: &mut Graph,
    id: Id,
    bindings: &BTreeMap<String, f64>,
    a: &Assumptions,
) -> Result<(Option<Id>, Option<f64>)> {
    if has_indefinite_integral(g, id) {
        return Err(Error::Unsupported(
            "choose an integration constant before numeric evaluation".into(),
        ));
    }
    let id = if g.contains_approximate(id) {
        id
    } else {
        algebra::simplify(g, id, a)?
    };
    fn go(g: &mut Graph, id: Id, b: &BTreeMap<String, f64>) -> Result<Id> {
        let node = g.nodes[id].clone();
        match node {
            Node::Matrix { .. } | Node::Equation(..) | Node::Solutions { .. } => {
                let cs = node
                    .children()
                    .into_iter()
                    .map(|c| go(g, c, b))
                    .collect::<Result<Vec<_>>>()?;
                g.intern(rebuild(&node, &cs))
            }
            _ => {
                let v = g.numeric(id, b)?;
                g.rat(Rational::from_float(v).ok_or(Error::Limit)?)
            }
        }
    }
    if let Some(dependent) = g.dependent_symbol(id)
        && !bindings.contains_key(&dependent)
        && let Node::Equation(left, right) = g.nodes[id]
    {
        let right = go(g, right, bindings)?;
        return Ok((Some(g.intern(Node::Equation(left, right))?), None));
    }
    if matches!(
        g.nodes[id],
        Node::Matrix { .. } | Node::Equation(..) | Node::Solutions { .. }
    ) {
        Ok((Some(go(g, id, bindings)?), None))
    } else {
        Ok((None, Some(g.numeric(id, bindings)?)))
    }
}

pub fn kind(g: &Graph, id: Id) -> &'static str {
    match g.nodes[id] {
        Node::Integral { .. } => "integral",
        Node::Derivative { .. } => "derivative",
        Node::Aggregate { .. } => "aggregate",
        _ => match shape(g, id) {
            Ok(Shape::Matrix(..)) => "matrix",
            Ok(Shape::Relation) => "equation",
            Ok(Shape::RootIntervals) => "root_intervals",
            Ok(Shape::Solutions) => "solutions",
            _ => "scalar",
        },
    }
}
pub fn has_indefinite_integral(g: &Graph, root: Id) -> bool {
    let mut todo = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = todo.pop() {
        if matches!(g.nodes[id], Node::Integral { lower: None, .. }) {
            return true;
        }
        if seen.insert(id) {
            todo.extend(g.nodes[id].children());
        }
    }
    false
}

#[cfg(test)]
mod affine_primitive_tests {
    use super::*;
    #[test]
    fn affine_primitives_differentiate_back_to_the_integrand() {
        for source in [
            "sin(2*x+1)",
            "cos(-3*x+2)",
            "exp(x/3-1/2)",
            "sin(x)",
            "3*sin(2*x+1)",
            "cos(3*x)/5",
            "exp(2*x)*(-2/3)",
            "x*exp(2*x)",
            "x*sin(2*x)",
            "x*exp(x^2)",
            "x*cos(x^2+1)",
            "(3*x^2+2)*sin(x^3+2*x)",
            "(x^2+1)*cos(-3*x+1)",
            "sin(x/2)*(x^3-x)",
            "(x^3+2*x-1)*exp(-3*x+1)",
            "exp(x/2)*(x^2+1)",
        ] {
            let mut g = Graph::default();
            let parsed = crate::parser::parse(&mut g, source).unwrap();
            let root = algebra::simplify(&mut g, parsed, &BTreeMap::new()).unwrap();
            let antiderivative = primitive(&mut g, root, "x", None).unwrap();
            let derivative =
                algebra::differentiate(&mut g, antiderivative, "x", &BTreeMap::new()).unwrap();
            for x in [-0.7, 0.0, 0.4, 1.2] {
                let values = BTreeMap::from([("x".into(), x)]);
                let expected = g.numeric(root, &values).unwrap();
                assert!(
                    (g.numeric(derivative, &values).unwrap() - expected).abs() < 1e-12,
                    "{source}"
                );
            }
        }
    }
    #[test]
    fn nonlinear_and_unknown_slopes_remain_unsupported() {
        for source in [
            "sin(x^2)",
            "cos(a*x)",
            "exp(1/x)",
            "x^2*sin(x^2)",
            "sin(x)/x",
            "sin(x)/0",
        ] {
            let mut g = Graph::default();
            let root = crate::parser::parse(&mut g, source).unwrap();
            assert!(primitive(&mut g, root, "x", None).is_err());
        }
    }
}
