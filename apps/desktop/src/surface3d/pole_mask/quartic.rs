//! Conservative range tests for a general bivariate quartic. All geometry is
//! queried in the renderer's [-2,2] coordinates. Translate and scale the
//! polynomial once with exact rationals, then enclose the coefficients and
//! every range operation with outward rounding.
use super::{Vertex, polynomial::Polynomial};
use num_traits::{One, Signed, ToPrimitive, Zero};
use symbio_core::graph::Rational;

#[derive(Clone, Copy, Default)]
struct Interval {
    lo: f64,
    hi: f64,
}
impl Interval {
    fn point(v: f64) -> Self {
        Self { lo: v, hi: v }
    }
    fn add(self, other: Self) -> Self {
        Self {
            lo: (self.lo + other.lo).next_down(),
            hi: (self.hi + other.hi).next_up(),
        }
    }
    fn mul(self, other: Self) -> Self {
        let ends = [
            self.lo * other.lo,
            self.lo * other.hi,
            self.hi * other.lo,
            self.hi * other.hi,
        ];
        Self {
            lo: ends.into_iter().fold(f64::INFINITY, f64::min).next_down(),
            hi: ends.into_iter().fold(f64::NEG_INFINITY, f64::max).next_up(),
        }
    }
    fn contains_zero(self) -> bool {
        self.lo <= 0. && self.hi >= 0.
    }
    fn midpoint(self) -> f64 {
        (self.lo + self.hi) * 0.5
    }
    fn powers(self) -> [Self; 5] {
        let mut square = self.mul(self);
        if self.contains_zero() {
            square.lo = 0.;
        }
        [
            Self::point(1.),
            self,
            square,
            square.mul(self),
            square.mul(square),
        ]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Bounds([Interval; 2]);
impl Bounds {
    pub(super) fn of<const N: usize>(vertices: [Vertex; N]) -> Self {
        Self([0, 2].map(|axis| {
            let values = vertices.map(|v| f64::from(v.position[axis]));
            Interval {
                lo: values.into_iter().fold(f64::INFINITY, f64::min),
                hi: values.into_iter().fold(f64::NEG_INFINITY, f64::max),
            }
        }))
    }
}

// Coefficient of d^k in (mid + d)^n.
fn translation(mid: f64) -> [[Interval; 5]; 5] {
    const BINOMIAL: [[u8; 5]; 5] = [
        [1, 0, 0, 0, 0],
        [1, 1, 0, 0, 0],
        [1, 2, 1, 0, 0],
        [1, 3, 3, 1, 0],
        [1, 4, 6, 4, 1],
    ];
    let powers = Interval::point(mid).powers();
    let mut result = [[Interval::point(0.); 5]; 5];
    for (n, row) in result.iter_mut().enumerate() {
        for (k, value) in row.iter_mut().enumerate().take(n + 1) {
            *value = powers[n - k].mul(Interval::point(f64::from(BINOMIAL[n][k])));
        }
    }
    result
}

struct Term {
    x: usize,
    y: usize,
    coefficient: Interval,
}
pub(super) struct Quartic(Vec<Term>);

// Coefficients of (origin + scale*u)^n for n = 0..4.
fn axis_powers(range: [f64; 2]) -> Option<[[Rational; 5]; 5]> {
    let lo = Rational::from_float(range[0])?;
    let hi = Rational::from_float(range[1])?;
    let origin = (&lo + &hi) / Rational::from_integer(2.into());
    let scale = (hi - lo) / Rational::from_integer(4.into());
    let mut powers: [[Rational; 5]; 5] = Default::default();
    powers[0][0] = Rational::one();
    for n in 1..=4 {
        for i in 0..=n {
            powers[n][i] = &origin * &powers[n - 1][i];
            if i > 0 {
                let higher = &scale * &powers[n - 1][i - 1];
                powers[n][i] += higher;
            }
        }
    }
    Some(powers)
}

impl Quartic {
    pub(super) fn new(p: Polynomial, x: [f64; 2], y: [f64; 2]) -> Option<Self> {
        let transformed = Self::transform(p, x, y)?;
        let scale = transformed.terms.values().map(Signed::abs).max()?;
        if scale.is_zero() {
            return None;
        }
        Self::with_scale(transformed, scale)
    }

    fn transform(p: Polynomial, x: [f64; 2], y: [f64; 2]) -> Option<Polynomial> {
        let xs = axis_powers(x)?;
        let ys = axis_powers(y)?;
        let mut transformed = Polynomial::default();
        for ((i, j), c) in p.terms {
            for (k, u) in xs[i][..=i].iter().enumerate() {
                for (l, v) in ys[j][..=j].iter().enumerate() {
                    *transformed.terms.entry((k, l)).or_default() += &c * u * v;
                }
            }
        }
        Some(transformed)
    }

    fn with_scale(transformed: Polynomial, scale: Rational) -> Option<Self> {
        let mut terms = Vec::new();
        for ((x, y), value) in transformed.terms {
            if !value.is_zero() {
                let nearest = (value / &scale).to_f64()?;
                terms.push(Term {
                    x,
                    y,
                    coefficient: Interval {
                        lo: nearest.next_down(),
                        hi: nearest.next_up(),
                    },
                });
            }
        }
        Some(Self(terms))
    }

    pub(super) fn may_vanish(&self, bounds: Bounds) -> bool {
        self.may_contain(bounds, Interval::contains_zero)
    }

    fn may_contain(&self, Bounds([x, y]): Bounds, hit: impl Fn(Interval) -> bool) -> bool {
        let xs = x.powers();
        let ys = y.powers();
        let evaluate = |xs: [Interval; 5], ys: [Interval; 5]| {
            self.0.iter().fold(Interval::point(0.), |sum, t| {
                sum.add(t.coefficient.mul(xs[t.x]).mul(ys[t.y]))
            })
        };
        if !hit(evaluate(xs, ys)) {
            return false;
        }
        if self.0.iter().all(|t| t.x + t.y <= 1) {
            return true;
        }

        // Re-expand at the box center before bounding each displacement.
        // Like powers must be combined first: far from the viewport origin,
        // enclosing them separately can erase even the interior of a small loop.
        let shifts = [x, y].map(|axis| axis.midpoint());
        let [tx, ty] = shifts.map(translation);
        let mut local = [[Interval::point(0.); 5]; 5];
        for term in &self.0 {
            for (i, row) in local.iter_mut().enumerate().take(term.x + 1) {
                let factor = term.coefficient.mul(tx[term.x][i]);
                for (j, c) in row.iter_mut().enumerate().take(term.y + 1) {
                    *c = c.add(factor.mul(ty[term.y][j]));
                }
            }
        }
        let dx = x.add(Interval::point(-shifts[0])).powers();
        let dy = y.add(Interval::point(-shifts[1])).powers();
        let mut bound = Interval::point(0.);
        for (i, row) in local.iter().enumerate() {
            for (j, c) in row[..=4 - i].iter().enumerate() {
                bound = bound.add(c.mul(dx[i]).mul(dy[j]));
            }
        }
        hit(bound)
    }
}

/// Zeros occur at phase / π = n (sine) or n + 1/2 (cosine).
/// Test a whole interval in constant time, even across many periods.
pub(super) struct Periodic {
    phase: Quartic,
    offset: f64,
}

impl Periodic {
    pub(super) fn new(p: Polynomial, ranges: [[f64; 2]; 2], cosine: bool) -> Option<Self> {
        let phase = Quartic::transform(p, ranges[0], ranges[1])?;
        // Unlike a zero test on a polynomial, the absolute scale matters here.
        let phase = Quartic::with_scale(phase, Rational::one())?;
        Some(Self {
            phase,
            offset: if cosine { -0.5 } else { 0. },
        })
    }

    pub(super) fn may_vanish(&self, bounds: Bounds) -> bool {
        let reciprocal = std::f64::consts::FRAC_1_PI;
        let inverse_pi = Interval {
            lo: reciprocal.next_down(),
            hi: reciprocal.next_up(),
        };
        self.phase.may_contain(bounds, |phase| {
            let periods = phase.mul(inverse_pi).add(Interval::point(self.offset));
            !periods.lo.is_finite()
                || !periods.hi.is_finite()
                || periods.lo.ceil() <= periods.hi.floor()
        })
    }
}
