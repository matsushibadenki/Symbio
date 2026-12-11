//! Collect bivariate polynomials through degree two before converting to GPU
//! coordinates. Exact completion of squares distinguishes a point from a tiny
//! ellipse or a strictly positive minimum even after a large translation.
use super::{BTreeMap, Conic, Graph, Id, Node};
use num_traits::{One, Signed, ToPrimitive, Zero};
use symbio_core::graph::Rational;

#[derive(Clone, Default)]
struct Quadratic {
    // 1, x, y, x², xy, y²
    coefficients: [Rational; 6],
}

impl Quadratic {
    fn term(index: usize, value: Rational) -> Self {
        let mut polynomial = Self::default();
        polynomial.coefficients[index] = value;
        polynomial
    }

    fn constant(&self) -> Option<&Rational> {
        self.coefficients[1..]
            .iter()
            .all(Zero::is_zero)
            .then_some(&self.coefficients[0])
    }

    fn scale(&self, k: &Rational) -> Self {
        Self {
            coefficients: std::array::from_fn(|i| &self.coefficients[i] * k),
        }
    }

    fn product(&self, other: &Self) -> Option<Self> {
        if let Some(k) = self.constant() {
            return Some(other.scale(k));
        }
        if let Some(k) = other.constant() {
            return Some(self.scale(k));
        }
        if self.coefficients[3..]
            .iter()
            .chain(&other.coefficients[3..])
            .any(|v| !v.is_zero())
        {
            return None;
        }
        let [a, x, y, ..] = &self.coefficients;
        let [b, u, v, ..] = &other.coefficients;
        Some(Self {
            coefficients: [
                a * b,
                a * u + b * x,
                a * v + b * y,
                x * u,
                x * v + y * u,
                y * v,
            ],
        })
    }

    fn conic(self) -> Option<Conic> {
        let mut coefficients = self.coefficients;
        if coefficients[3].is_negative() {
            coefficients = coefficients.map(|n| -n);
        }
        let [constant, x, y, xx, xy, yy] = coefficients;
        if xx.is_zero() {
            return None;
        }
        // xx (x + shear*y + shift_x)² + weight_y (y + shift_y)² − level.
        let twice_xx = &xx + &xx;
        let shear = &xy / &twice_xx;
        let shift_x = &x / &twice_xx;
        let weight_y = yy - &xx * &shear * &shear;
        if !weight_y.is_positive() {
            return None;
        }
        let shift_y = (y - &xy * &shift_x) / (&weight_y + &weight_y);
        let level = &xx * &shift_x * &shift_x + &weight_y * &shift_y * &shift_y - constant;
        if level.is_negative() {
            return None;
        }

        // Divide out a common positive scale before the float64 conversion.
        let scale = (&xx).max(&weight_y).max(&level);
        Some(Conic {
            axes: [
                (
                    finite(&(&xx / scale))?,
                    [1., finite(&shear)?, finite(&shift_x)?],
                ),
                (finite(&(&weight_y / scale))?, [0., 1., finite(&shift_y)?]),
            ],
            level: finite(&(&level / scale))?,
        })
    }
}

fn finite(value: &Rational) -> Option<f64> {
    let rounded = value.to_f64()?;
    (rounded.is_finite() && (rounded != 0. || value.is_zero())).then_some(rounded)
}

struct Reader<'a> {
    graph: &'a Graph,
    params: &'a BTreeMap<String, f64>,
    remaining: usize,
}

impl Reader<'_> {
    fn polynomial(&mut self, id: Id) -> Option<Quadratic> {
        self.remaining = self.remaining.checked_sub(1)?;
        let node = &self.graph.nodes[id];
        let polynomial = match node {
            Node::Number(_) => Quadratic::term(0, self.graph.value(id)?),
            Node::Symbol(name) if name == "x" => Quadratic::term(1, Rational::one()),
            Node::Symbol(name) if name == "y" => Quadratic::term(2, Rational::one()),
            Node::Symbol(_) | Node::Approximate { .. } | Node::Constant(_) => Quadratic::term(
                0,
                Rational::from_float(self.graph.numeric(id, self.params).ok()?)?,
            ),
            Node::Add(a, b) | Node::Sub(a, b) => {
                let mut left = self.polynomial(*a)?;
                let right = self.polynomial(*b)?;
                let subtract = matches!(node, Node::Sub(..));
                for (l, r) in left.coefficients.iter_mut().zip(right.coefficients) {
                    if subtract {
                        *l -= r;
                    } else {
                        *l += r;
                    }
                }
                left
            }
            Node::Mul(a, b) => self.polynomial(*a)?.product(&self.polynomial(*b)?)?,
            Node::Div(a, b) => {
                let divisor = self.polynomial(*b)?;
                let k = divisor.constant()?;
                if k.is_zero() {
                    return None;
                }
                self.polynomial(*a)?.scale(&k.recip())
            }
            Node::Pow(a, b) => {
                let exponent = self.polynomial(*b)?;
                let k = exponent.constant()?;
                let base = self.polynomial(*a)?;
                if k.is_one() {
                    base
                } else if *k == Rational::from_integer(2.into()) {
                    base.product(&base)?
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        polynomial
            .coefficients
            .iter()
            .all(|r| r.numer().bits() <= 4096 && r.denom().bits() <= 4096)
            .then_some(polynomial)
    }
}

pub(super) fn read_conic(graph: &Graph, id: Id, params: &BTreeMap<String, f64>) -> Option<Conic> {
    Reader {
        graph,
        params,
        remaining: 192,
    }
    .polynomial(id)?
    .conic()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(source: &str) -> Option<f64> {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(&mut graph, source).unwrap();
        read_conic(&graph, root, &BTreeMap::new()).map(|c| c.level)
    }

    #[test]
    fn translation_preserves_the_exact_sign_of_the_minimum() {
        let point = "x^2-200000000*x+10000000000000000+y^2";
        assert_eq!(level(point), Some(0.));
        assert_eq!(level(&format!("-({point})")), Some(0.));
        assert!(level(&format!("{point}-1/1000000000")).unwrap() > 0.);
        assert_eq!(level(&format!("{point}+1/1000000000")), None);
        for unsupported in ["x^2-y^2", "x^2+2*x*y+y^2", "x^3+y^2"] {
            assert_eq!(level(unsupported), None);
        }
    }
}
