use crate::{
    Error, Result,
    graph::{Graph, Id, Node, Rational, VectorOperand},
    model::{Assumption, Domain},
};
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::{BTreeMap, HashMap};
pub type Assumptions = BTreeMap<String, Assumption>;
const MAX_MONOMIAL_EXPONENT: u32 = 256;
fn nonzero(g: &Graph, id: Id, a: &Assumptions) -> bool {
    g.value(id).is_some_and(|v| !v.is_zero())
        || matches!(&g.nodes[id],Node::Symbol(s) if a.get(s).is_some_and(|v| !v.accepts_exact(|bound| Rational::zero().cmp(bound))))
}
fn total(g: &Graph, id: Id) -> bool {
    match &g.nodes[id] {
        Node::Number(_) | Node::Symbol(_) | Node::Constant(_) => true,
        Node::Add(a, b) | Node::Sub(a, b) | Node::Mul(a, b) => total(g, *a) && total(g, *b),
        Node::Pow(a, b) => {
            g.value(*b)
                .is_some_and(|v| v.is_integer() && v.is_positive())
                && total(g, *a)
        }
        _ => false,
    }
}
fn selector_index(g: &Graph, id: Id, bound: usize) -> Result<usize> {
    g.value(id)
        .filter(|value| value.is_integer())
        .and_then(|value| value.to_usize())
        .filter(|index| (1..=bound).contains(index))
        .ok_or_else(|| Error::Domain("selector index must be an in-range integer".into()))
}

pub fn simplify(g: &mut Graph, root: Id, a: &Assumptions) -> Result<Id> {
    fn go(
        g: &mut Graph,
        id: Id,
        a: &Assumptions,
        memo: &mut HashMap<Id, Id>,
        depth: usize,
    ) -> Result<Id> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        if let Some(v) = memo.get(&id) {
            return Ok(*v);
        }
        let n = g.nodes[id].clone();
        if matches!(n, Node::Reference(_)) {
            return Err(Error::Invalid("unresolved cell reference".into()));
        }
        if matches!(
            n,
            Node::Constant(_)
                | Node::Integral { .. }
                | Node::Derivative { .. }
                | Node::Aggregate { .. }
                | Node::Matrix { .. }
                | Node::Equation(..)
                | Node::RootIntervals(..)
                | Node::Solutions { .. }
        ) {
            let result = crate::structured::reduce(g, id, a)?;
            memo.insert(id, result);
            return Ok(result);
        }
        let children = n.children();
        let mut out = vec![];
        for c in children {
            out.push(go(g, c, a, memo, depth + 1)?)
        }
        let result = match n {
            Node::Number(_) | Node::Symbol(_) => id,
            Node::DiagonalMatrix(..) => {
                let order = out.len();
                let zero = g.number(0)?;
                let mut entries = vec![zero; order * order];
                for (i, value) in out.into_iter().enumerate() {
                    entries[i * (order + 1)] = value;
                }
                g.intern(Node::Matrix {
                    rows: order,
                    cols: order,
                    entries,
                })?
            }
            Node::ScalarMatrix(order, _) => {
                let order = crate::structured::matrix_dimension(g, order)?;
                let zero = g.number(0)?;
                let mut entries = vec![zero; order * order];
                for i in 0..order {
                    entries[i * (order + 1)] = out[1];
                }
                g.intern(Node::Matrix {
                    rows: order,
                    cols: order,
                    entries,
                })?
            }
            Node::ConstantMatrix(order, _) => {
                let order = crate::structured::matrix_dimension(g, order)?;
                g.intern(Node::Matrix {
                    rows: order,
                    cols: order,
                    entries: vec![out[1]; order * order],
                })?
            }
            Node::ZeroMatrix(rows, cols) => {
                let rows = crate::structured::matrix_dimension(g, rows)?;
                let cols = crate::structured::matrix_dimension(g, cols)?;
                let zero = g.number(0)?;
                g.intern(Node::Matrix {
                    rows,
                    cols,
                    entries: vec![zero; rows * cols],
                })?
            }
            Node::MatrixTensor(..) | Node::VectorTensor(..) => {
                let mut result = out[0];
                for &operand in &out[1..] {
                    let (
                        Node::Matrix {
                            rows,
                            cols,
                            entries: left,
                        },
                        Node::Matrix {
                            rows: height,
                            cols: width,
                            entries: right,
                        },
                    ) = (g.nodes[result].clone(), g.nodes[operand].clone())
                    else {
                        return Err(Error::Domain(
                            "matrix tensor requires matrix operands".into(),
                        ));
                    };
                    let (result_rows, result_cols) = (rows * height, cols * width);
                    if result_rows > 8 || result_cols > 8 {
                        return Err(Error::Limit);
                    }
                    let mut entries = Vec::with_capacity(result_rows * result_cols);
                    for row in 0..result_rows {
                        for col in 0..result_cols {
                            let x = left[(row / height) * cols + col / width];
                            let y = right[(row % height) * width + col % width];
                            let product = g.intern(Node::Mul(x, y))?;
                            entries.push(go(g, product, a, memo, depth + 1)?);
                        }
                    }
                    result = g.intern(Node::Matrix {
                        rows: result_rows,
                        cols: result_cols,
                        entries,
                    })?;
                }
                result
            }
            Node::OuterProduct(left, right) => {
                let (rows, cols) = (left.len(), right.len());
                let (left, right) = out.split_at(rows);
                let mut entries = Vec::with_capacity(rows * cols);
                for &x in left {
                    for &y in right {
                        let product = g.intern(Node::Mul(x, y))?;
                        entries.push(go(g, product, a, memo, depth + 1)?);
                    }
                }
                g.intern(Node::Matrix {
                    rows,
                    cols,
                    entries,
                })?
            }
            Node::VectorProduct(left, right) => {
                if left.len() != 3 || right.len() != 3 {
                    return Err(Error::Domain(
                        "vector product requires two three-component vectors".into(),
                    ));
                }
                let (left, right) = out.split_at(3);
                let mut entries = Vec::with_capacity(3);
                for (j, k) in [(1, 2), (2, 0), (0, 1)] {
                    let forward = g.intern(Node::Mul(left[j], right[k]))?;
                    let reverse = g.intern(Node::Mul(left[k], right[j]))?;
                    let component = g.intern(Node::Sub(forward, reverse))?;
                    entries.push(go(g, component, a, memo, depth + 1)?);
                }
                g.intern(Node::Matrix {
                    rows: 1,
                    cols: 3,
                    entries,
                })?
            }
            Node::ScalarProduct(left, right) => {
                if left.len() != right.len() {
                    return Err(Error::Domain(
                        "scalar product requires equal vector lengths".into(),
                    ));
                }
                let (left, right) = out.split_at(left.len());
                let mut sum = g.number(0)?;
                for (&x, &y) in left.iter().zip(right) {
                    let product = g.intern(Node::Mul(x, y))?;
                    sum = g.intern(Node::Add(sum, product))?;
                }
                go(g, sum, a, memo, depth + 1)?
            }
            Node::TensorScalarProduct(left, right) => {
                let (left_children, right_children) = out.split_at(left.children().len());
                let entries = |operand: &VectorOperand, children: &[Id]| -> Result<Vec<Id>> {
                    match operand {
                        VectorOperand::Entries(_) => Ok(children.to_vec()),
                        VectorOperand::Tensor(_) => match &g.nodes[children[0]] {
                            Node::Matrix {
                                rows: 1, entries, ..
                            } => Ok(entries.clone()),
                            _ => Err(Error::Domain("row vector required".into())),
                        },
                    }
                };
                let left = entries(&left, left_children)?;
                let right = entries(&right, right_children)?;
                let product = g.intern(Node::ScalarProduct(left, right))?;
                go(g, product, a, memo, depth + 1)?
            }
            Node::VectorTensorSize(..) => {
                let Node::Matrix { rows: 1, cols, .. } = g.nodes[out[0]] else {
                    return Err(Error::Domain("row vector required".into()));
                };
                g.number(cols as i64)?
            }
            Node::VectorSize(entries) => g.number(entries.len() as i64)?,
            Node::VectorTensorSelector(..) => {
                let Node::Matrix {
                    rows: 1, entries, ..
                } = &g.nodes[out[1]]
                else {
                    return Err(Error::Domain("row vector required".into()));
                };
                entries[selector_index(g, out[0], entries.len())? - 1]
            }
            Node::VectorSelector(..) => out[selector_index(g, out[0], out.len() - 1)?],
            Node::MatrixSelector(..) => {
                let Node::Matrix {
                    rows,
                    cols,
                    entries,
                } = &g.nodes[out[2]]
                else {
                    return Err(Error::Domain("matrix required".into()));
                };
                let row = selector_index(g, out[0], *rows)?;
                let column = selector_index(g, out[1], *cols)?;
                entries[(row - 1) * cols + column - 1]
            }
            Node::Apply(name, _) => g.intern(Node::Apply(name, out))?,
            Node::Call(f, order) if f == "identity" => {
                let order = crate::structured::matrix_dimension(g, order)?;
                let zero = g.number(0)?;
                let one = g.number(1)?;
                let mut entries = vec![zero; order * order];
                for i in 0..order {
                    entries[i * (order + 1)] = one;
                }
                g.intern(Node::Matrix {
                    rows: order,
                    cols: order,
                    entries,
                })?
            }
            Node::Call(f, _) => {
                let v = out[0];
                if [
                    "det",
                    "inverse",
                    "transpose",
                    "trace",
                    "rank",
                    "rowcount",
                    "columncount",
                ]
                .contains(&f.as_str())
                {
                    let r = crate::structured::matrix_call(g, &f, v, a)?;
                    memo.insert(id, r);
                    return Ok(r);
                }
                match (f.as_str(), g.nodes[v].clone()) {
                    ("sqrt", _) if g.value(v).is_some_and(|v| !v.is_negative()) => {
                        let q = g.value(v).unwrap();
                        let n = q.numer().sqrt();
                        let d = q.denom().sqrt();
                        if &n * &n == *q.numer() && &d * &d == *q.denom() {
                            g.rat(Rational::new(n, d))?
                        } else {
                            g.intern(Node::Call(f, v))?
                        }
                    }
                    ("sin", Node::Constant(s)) if s == "pi" => g.number(0)?,
                    ("cos", Node::Constant(s)) if s == "pi" => g.number(-1)?,
                    ("sin" | "dilog", _) if g.value(v).is_some_and(|v| v.is_zero()) => {
                        g.number(0)?
                    }
                    ("cos" | "exp", _) if g.value(v).is_some_and(|v| v.is_zero()) => g.number(1)?,
                    ("log", _) if g.value(v).is_some_and(|v| v.is_one()) => g.number(0)?,
                    ("floor", _) if g.value(v).is_some() => g.rat(g.value(v).unwrap().floor())?,
                    ("ceil", _) if g.value(v).is_some() => g.rat(g.value(v).unwrap().ceil())?,
                    ("sqrt", Node::Pow(base, power))
                        if g.value(power) == Some(Rational::from_integer(2.into())) =>
                    {
                        if let Node::Symbol(s) = &g.nodes[base] {
                            match a.get(s).map(|a| &a.domain) {
                                Some(Domain::Positive | Domain::Nonnegative) => base,
                                Some(Domain::Negative | Domain::Nonpositive) => {
                                    let zero = g.number(0)?;
                                    g.intern(Node::Sub(zero, base))?
                                }
                                Some(Domain::Interval(i)) if i.nonnegative() => base,
                                Some(Domain::Interval(i)) if i.nonpositive() => {
                                    let zero = g.number(0)?;
                                    g.intern(Node::Sub(zero, base))?
                                }
                                Some(Domain::Real | Domain::Interval(_)) => {
                                    g.intern(Node::Call("abs".into(), base))?
                                }
                                _ => g.intern(Node::Call(f, v))?,
                            }
                        } else {
                            g.intern(Node::Call(f, v))?
                        }
                    }
                    ("abs", _) if g.value(v).is_some() => g.rat(g.value(v).unwrap().abs())?,
                    _ => g.intern(Node::Call(f, v))?,
                }
            }
            n => {
                let (x, y) = (out[0], out[1]);
                if let Some(result) = crate::structured::matrix_binary(g, &n, x, y, a)? {
                    memo.insert(id, result);
                    return Ok(result);
                }
                let xv = g.value(x);
                let yv = g.value(y);
                let zero = Rational::zero();
                let one = Rational::one();
                if matches!(n, Node::Div(..)) && yv == Some(zero.clone()) {
                    return Err(Error::Domain("division by zero".into()));
                }
                if let (Some(xv), Some(yv)) = (&xv, &yv) {
                    let r = match n {
                        Node::Add(..) => Some(xv + yv),
                        Node::Sub(..) => Some(xv - yv),
                        Node::Mul(..) => Some(xv * yv),
                        Node::Div(..) => Some(xv / yv),
                        Node::Pow(..) => {
                            if xv.is_zero() && yv <= &zero {
                                return Err(Error::Domain("undefined power".into()));
                            }
                            if yv.is_integer() {
                                let e = yv.to_integer().to_i32().ok_or(Error::Limit)?;
                                let magnitude = e.unsigned_abs();
                                if magnitude > MAX_MONOMIAL_EXPONENT + 1
                                    || (magnitude > 64
                                        && (xv.numer().bits() + xv.denom().bits())
                                            * u64::from(magnitude)
                                            > 16_384)
                                {
                                    return Err(Error::Limit);
                                }
                                Some(xv.pow(e))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some(r) = r {
                        let v = g.rat(r)?;
                        memo.insert(id, v);
                        return Ok(v);
                    }
                }
                match n {
                    Node::Add(..) if xv == Some(zero.clone()) => y,
                    Node::Add(..) | Node::Sub(..) if yv == Some(zero.clone()) => x,
                    Node::Mul(..)
                        if (xv == Some(zero.clone())
                            && matches!(&g.nodes[y], Node::Call(f, arg) if ["sin", "cos", "exp"].contains(&f.as_str()) && g.value(*arg).is_some()))
                            || (yv == Some(zero.clone())
                                && matches!(&g.nodes[x], Node::Call(f, arg) if ["sin", "cos", "exp"].contains(&f.as_str()) && g.value(*arg).is_some())) =>
                    {
                        g.number(0)?
                    }
                    Node::Mul(..) if xv == Some(one.clone()) => y,
                    Node::Mul(..) | Node::Div(..) if yv == Some(one.clone()) => x,
                    Node::Mul(..)
                        if (xv == Some(zero.clone()) && total(g, y))
                            || (yv == Some(zero.clone()) && total(g, x)) =>
                    {
                        g.number(0)?
                    }
                    Node::Div(..) if x == y && nonzero(g, x, a) => g.number(1)?,
                    Node::Pow(..) if yv == Some(one) => x,
                    Node::Pow(..) if yv == Some(zero) && nonzero(g, x, a) => g.number(1)?,
                    Node::Add(..) => g.intern(Node::Add(x, y))?,
                    Node::Sub(..) => g.intern(Node::Sub(x, y))?,
                    Node::Mul(..) => g.intern(Node::Mul(x, y))?,
                    Node::Div(..) => g.intern(Node::Div(x, y))?,
                    _ => g.intern(Node::Pow(x, y))?,
                }
            }
        };
        memo.insert(id, result);
        Ok(result)
    }
    let result = go(g, root, a, &mut HashMap::new(), 0)?;
    let symbols = g.symbols(result);
    if symbols.len() == 1 {
        let variable = symbols.first().unwrap();
        if let Ok(p) = polynomial(g, result, variable, 0) {
            return from_polynomial(g, &p, variable);
        }
    }
    Ok(result)
}
pub type Polynomial = BTreeMap<u32, Rational>;
fn add(mut a: Polynomial, b: Polynomial, sign: i64) -> Polynomial {
    for (p, c) in b {
        *a.entry(p).or_default() += c * Rational::from_integer(sign.into());
    }
    a.retain(|_, c| !c.is_zero());
    a
}
fn mul(a: &Polynomial, b: &Polynomial) -> Result<Polynomial> {
    let mut p = Polynomial::new();
    for (i, x) in a {
        for (j, y) in b {
            if i + j > 32 {
                return Err(Error::Limit);
            }
            *p.entry(i + j).or_default() += x * y;
        }
    }
    Ok(p)
}
pub fn polynomial(g: &Graph, id: Id, var: &str, depth: usize) -> Result<Polynomial> {
    let mut remaining = usize::MAX;
    read_polynomial(g, id, var, depth, &mut remaining, None)
}

/// Exact extraction for bounded operations. Limit intermediate powers as well
/// as the final polynomial so a nested constant power cannot expand unchecked.
pub(crate) fn bounded_polynomial(g: &Graph, id: Id, var: &str) -> Result<Polynomial> {
    let mut remaining = 8192;
    read_polynomial(g, id, var, 0, &mut remaining, Some(256))
}

fn check_coefficients(p: &Polynomial, max_bits: Option<u64>) -> Result<()> {
    if let Some(limit) = max_bits
        && p.values()
            .any(|c| c.numer().bits() > limit || c.denom().bits() > limit)
    {
        return Err(Error::Limit);
    }
    Ok(())
}

fn read_polynomial(
    g: &Graph,
    id: Id,
    var: &str,
    depth: usize,
    remaining: &mut usize,
    max_bits: Option<u64>,
) -> Result<Polynomial> {
    if depth > 64 || *remaining == 0 {
        return Err(Error::Limit);
    }
    *remaining -= 1;
    let mut p = |i| read_polynomial(g, i, var, depth + 1, remaining, max_bits);
    let polynomial = match &g.nodes[id] {
        Node::Number(s) => Ok(BTreeMap::from([(0, crate::graph::rational(s)?)])),
        Node::Symbol(s) if s == var => Ok(BTreeMap::from([(1, Rational::one())])),
        Node::Add(a, b) => Ok(add(p(*a)?, p(*b)?, 1)),
        Node::Sub(a, b) => Ok(add(p(*a)?, p(*b)?, -1)),
        Node::Mul(a, b) => mul(&p(*a)?, &p(*b)?),
        Node::Div(a, b) => {
            let d = g
                .value(*b)
                .filter(|v| !v.is_zero())
                .ok_or_else(|| Error::Unsupported("polynomial".into()))?;
            Ok(p(*a)?.into_iter().map(|(i, c)| (i, c / &d)).collect())
        }
        Node::Pow(a, b) => {
            let e = g
                .value(*b)
                .filter(|n| n.is_integer())
                .and_then(|n| n.to_u32())
                .filter(|n| *n > 0 && *n <= 32)
                .ok_or_else(|| Error::Unsupported("polynomial power".into()))?;
            let base = p(*a)?;
            let mut r = BTreeMap::from([(0, Rational::one())]);
            for _ in 0..e {
                r = mul(&r, &base)?;
                check_coefficients(&r, max_bits)?
            }
            Ok(r)
        }
        _ => Err(Error::Unsupported("polynomial".into())),
    }?;
    check_coefficients(&polynomial, max_bits)?;
    Ok(polynomial)
}
pub fn from_polynomial(g: &mut Graph, p: &Polynomial, var: &str) -> Result<Id> {
    let mut root = None;
    for (power, c) in p.iter().rev().filter(|(_, c)| !c.is_zero()) {
        let coefficient = g.rat(c.abs())?;
        let term = if *power == 0 {
            coefficient
        } else {
            let symbol = g.intern(Node::Symbol(var.into()))?;
            let powered = if *power == 1 {
                symbol
            } else {
                let exponent = g.number(*power as i64)?;
                g.intern(Node::Pow(symbol, exponent))?
            };
            if c.abs().is_one() {
                powered
            } else {
                g.intern(Node::Mul(coefficient, powered))?
            }
        };
        root = Some(match root {
            Some(a) => g.intern(if c.is_negative() {
                Node::Sub(a, term)
            } else {
                Node::Add(a, term)
            })?,
            None if c.is_negative() => {
                let zero = g.number(0)?;
                g.intern(Node::Sub(zero, term))?
            }
            None => term,
        });
    }
    match root {
        Some(id) => Ok(id),
        None => g.number(0),
    }
}
pub fn differentiate(g: &mut Graph, id: Id, var: &str, assumptions: &Assumptions) -> Result<Id> {
    fn go(g: &mut Graph, id: Id, var: &str, depth: usize) -> Result<Id> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        match g.nodes[id].clone() {
            Node::Number(_) => g.number(0),
            Node::Symbol(s) => g.number(i64::from(s == var)),
            Node::Add(a, b) | Node::Sub(a, b) => {
                let is_sub = matches!(g.nodes[id], Node::Sub(..));
                let da = go(g, a, var, depth + 1)?;
                let db = go(g, b, var, depth + 1)?;
                g.intern(if is_sub {
                    Node::Sub(da, db)
                } else {
                    Node::Add(da, db)
                })
            }
            Node::Mul(a, b) => {
                let da = go(g, a, var, depth + 1)?;
                let db = go(g, b, var, depth + 1)?;
                let left = g.intern(Node::Mul(da, b))?;
                let right = g.intern(Node::Mul(a, db))?;
                g.intern(Node::Add(left, right))
            }
            Node::Pow(base, exponent) => {
                let n = g
                    .value(exponent)
                    .filter(|n| n.is_integer() && n.is_positive())
                    .and_then(|n| n.to_i64())
                    .filter(|n| *n <= 32)
                    .ok_or_else(|| {
                        Error::Unsupported("differentiate: positive integer powers only".into())
                    })?;
                let d = go(g, base, var, depth + 1)?;
                if n == 1 {
                    return Ok(d);
                }
                let e = g.number(n - 1)?;
                let powered = g.intern(Node::Pow(base, e))?;
                let factor = g.intern(Node::Mul(exponent, powered))?;
                g.intern(Node::Mul(factor, d))
            }
            Node::Call(f, a) if ["sin", "cos", "exp"].contains(&f.as_str()) => {
                let da = go(g, a, var, depth + 1)?;
                let outer = g.intern(Node::Call(
                    if f == "sin" {
                        "cos"
                    } else if f == "cos" {
                        "sin"
                    } else {
                        "exp"
                    }
                    .into(),
                    a,
                ))?;
                let out = g.intern(Node::Mul(outer, da))?;
                if f == "cos" {
                    let neg = g.number(-1)?;
                    g.intern(Node::Mul(neg, out))
                } else {
                    Ok(out)
                }
            }
            Node::Div(a, b) if g.value(b).is_some_and(|v| !v.is_zero()) => {
                let d = go(g, a, var, depth + 1)?;
                g.intern(Node::Div(d, b))
            }
            _ => Err(Error::Unsupported("differentiate this expression".into())),
        }
    }
    let derivative = go(g, id, var, 0)?;
    simplify(g, derivative, assumptions)
}
pub fn integrate(g: &mut Graph, id: Id, var: &str) -> Result<Id> {
    // A single variable power needs one output term and no polynomial expansion.
    if let Node::Pow(base, exponent) = g.nodes[id]
        && matches!(&g.nodes[base], Node::Symbol(name) if name == var)
        && let Some(power) = g
            .value(exponent)
            .filter(|power| power.is_integer())
            .and_then(|power| power.to_u32())
            .filter(|power| (1..=MAX_MONOMIAL_EXPONENT).contains(power))
    {
        let power = power + 1;
        let terms = BTreeMap::from([(power, Rational::new(1.into(), power.into()))]);
        return from_polynomial(g, &terms, var);
    }
    let p = polynomial(g, id, var, 0)?;
    let integral = p
        .into_iter()
        .map(|(n, c)| (n + 1, c / Rational::from_integer((n + 1).into())))
        .collect();
    from_polynomial(g, &integral, var)
}
pub fn dimension(
    g: &Graph,
    id: Id,
    assumptions: &Assumptions,
    depth: usize,
) -> Result<Option<[i32; 3]>> {
    if depth > 64 {
        return Err(Error::Limit);
    }
    let d = |i| dimension(g, i, assumptions, depth + 1);
    let combine = |a: [i32; 3], b: [i32; 3], sign: i32| -> Result<[i32; 3]> {
        let v = std::array::from_fn(|i| a[i] + sign * b[i]);
        if v.iter().any(|n| n.abs() > 64) {
            Err(Error::Limit)
        } else {
            Ok(v)
        }
    };
    match &g.nodes[id] {
        Node::Reference(_) => Ok(None),
        Node::Approximate { .. } | Node::Constant(_) | Node::Number(_) => Ok(Some([0; 3])),
        Node::Matrix { .. }
        | Node::Integral { .. }
        | Node::Derivative { .. }
        | Node::Aggregate { .. }
        | Node::RootIntervals(..)
        | Node::Solutions { .. } => {
            for child in g.nodes[id].children() {
                d(child)?;
            }
            Ok(None)
        }
        Node::Equation(x, y) => {
            let (x, y) = (d(*x)?, d(*y)?);
            if x.is_some() && y.is_some() && x != y {
                return Err(Error::Domain("equation dimension mismatch".into()));
            }
            Ok(None)
        }
        Node::Symbol(s) => {
            let dim = assumptions.get(s).and_then(|a| a.dimension);
            if dim.is_some_and(|d| d.iter().any(|v| v.unsigned_abs() > 16)) {
                return Err(Error::Invalid("assumption dimension".into()));
            }
            Ok(dim)
        }
        Node::Add(a, b) | Node::Sub(a, b) => {
            let (x, y) = (d(*a)?, d(*b)?);
            if x.is_some() && y.is_some() && x != y {
                return Err(Error::Domain("dimension mismatch".into()));
            }
            Ok(x.filter(|_| y.is_some()))
        }
        Node::Mul(a, b) | Node::Div(a, b) => match (d(*a)?, d(*b)?) {
            (Some(a), Some(b)) => Ok(Some(combine(
                a,
                b,
                if matches!(g.nodes[id], Node::Div(..)) {
                    -1
                } else {
                    1
                },
            )?)),
            _ => Ok(None),
        },
        Node::Pow(a, b) => {
            if d(*b)?.is_some_and(|v| v != [0; 3]) {
                return Err(Error::Domain("dimensioned exponent".into()));
            }
            match (
                d(*a)?,
                g.value(*b)
                    .filter(|n| n.is_integer())
                    .and_then(|n| n.to_i32()),
            ) {
                (Some(a), Some(n)) if n.unsigned_abs() <= 32 => {
                    let out = a.map(|v| v * n);
                    if out.iter().any(|n| n.abs() > 64) {
                        return Err(Error::Limit);
                    }
                    Ok(Some(out))
                }
                _ => Ok(None),
            }
        }
        Node::ScalarProduct(..)
        | Node::VectorProduct(..)
        | Node::OuterProduct(..)
        | Node::DiagonalMatrix(..)
        | Node::ScalarMatrix(..)
        | Node::ConstantMatrix(..)
        | Node::ZeroMatrix(..)
        | Node::MatrixTensor(..)
        | Node::VectorTensor(..)
        | Node::TensorScalarProduct(..)
        | Node::VectorTensorSize(..)
        | Node::VectorSize(..)
        | Node::VectorTensorSelector(..)
        | Node::VectorSelector(..)
        | Node::MatrixSelector(..)
        | Node::Apply(..) => Ok(None),
        Node::Call(f, a) => {
            let dim = d(*a)?;
            if f == "abs" {
                return Ok(dim);
            }
            if f == "sqrt" {
                return Ok(dim
                    .filter(|d| d.iter().all(|v| v % 2 == 0))
                    .map(|d| d.map(|v| v / 2)));
            }
            if dim.is_some_and(|v| v != [0; 3]) {
                return Err(Error::Domain(
                    "function requires dimensionless input".into(),
                ));
            }
            Ok(dim.map(|_| [0; 3]))
        }
    }
}
