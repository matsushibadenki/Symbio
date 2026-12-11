//! Collect bivariate polynomials through degree four before converting to GPU
//! coordinates. Exact completion of squares distinguishes a point from a tiny
//! ellipse or a strictly positive minimum even after a large translation.
use super::{BTreeMap, Conic, Graph, Id, Node};
use num_traits::{One, Signed, ToPrimitive, Zero};
use symbio_core::graph::Rational;

#[derive(Clone, Default)]
pub(super) struct Polynomial {
    pub(super) terms: BTreeMap<(usize, usize), Rational>,
}

impl Polynomial {
    fn term(index: (usize, usize), value: Rational) -> Self {
        Self {
            terms: BTreeMap::from([(index, value)]),
        }
    }

    fn constant(&self) -> Option<Rational> {
        if self.terms.keys().any(|&index| index != (0, 0)) {
            return None;
        }
        Some(self.terms.get(&(0, 0)).cloned().unwrap_or_default())
    }

    fn add(&mut self, other: Self, subtract: bool) {
        for (index, value) in other.terms {
            let c = self.terms.entry(index).or_default();
            if subtract {
                *c -= value;
            } else {
                *c += value;
            }
        }
        self.terms.retain(|_, v| !v.is_zero());
    }

    fn product(&self, other: &Self) -> Option<Self> {
        let mut result = Self::default();
        for (&(i, j), a) in &self.terms {
            for (&(k, l), b) in &other.terms {
                if i + j + k + l > 4 {
                    return None;
                }
                *result.terms.entry((i + k, j + l)).or_default() += a * b;
            }
        }
        result.terms.retain(|_, v| !v.is_zero());
        Some(result)
    }

    pub(super) fn degree(&self) -> usize {
        self.terms.keys().map(|(i, j)| i + j).max().unwrap_or(0)
    }

    pub(super) fn conic(mut self) -> Option<Conic> {
        if self.degree() != 2 {
            return None;
        }
        let mut coefficients = [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)]
            .map(|key| self.terms.remove(&key).unwrap_or_default());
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
    fn polynomial(&mut self, id: Id) -> Option<Polynomial> {
        self.remaining = self.remaining.checked_sub(1)?;
        let node = &self.graph.nodes[id];
        let polynomial = match node {
            Node::Number(_) => Polynomial::term((0, 0), self.graph.value(id)?),
            Node::Symbol(name) if name == "x" => Polynomial::term((1, 0), Rational::one()),
            Node::Symbol(name) if name == "y" => Polynomial::term((0, 1), Rational::one()),
            Node::Symbol(_) | Node::Approximate { .. } | Node::Constant(_) => Polynomial::term(
                (0, 0),
                Rational::from_float(self.graph.numeric(id, self.params).ok()?)?,
            ),
            Node::Add(a, b) | Node::Sub(a, b) => {
                let mut left = self.polynomial(*a)?;
                let right = self.polynomial(*b)?;
                left.add(right, matches!(node, Node::Sub(..)));
                left
            }
            Node::Mul(a, b) => self.polynomial(*a)?.product(&self.polynomial(*b)?)?,
            Node::Div(a, b) => {
                let divisor = self.polynomial(*b)?;
                let k = divisor.constant()?;
                if k.is_zero() {
                    return None;
                }
                let mut p = self.polynomial(*a)?;
                for value in p.terms.values_mut() {
                    *value /= &k;
                }
                p
            }
            Node::Pow(a, b) => {
                let exponent = self.polynomial(*b)?;
                let k = exponent.constant()?;
                let base = self.polynomial(*a)?;
                let power = k.to_u8()?;
                if !k.is_integer() || !(1..=4).contains(&power) {
                    return None;
                }
                let mut result = base.clone();
                for _ in 1..power {
                    result = result.product(&base)?;
                }
                result
            }
            _ => return None,
        };
        polynomial
            .terms
            .values()
            .all(|r| r.numer().bits() <= 4096 && r.denom().bits() <= 4096)
            .then_some(polynomial)
    }
}

pub(super) fn read(graph: &Graph, id: Id, params: &BTreeMap<String, f64>) -> Option<Polynomial> {
    Reader {
        graph,
        params,
        remaining: 192,
    }
    .polynomial(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(source: &str) -> Option<f64> {
        let mut graph = Graph::default();
        let root = symbio_core::parser::parse(&mut graph, source).unwrap();
        read(&graph, root, &BTreeMap::new())?
            .conic()
            .map(|c| c.level)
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
