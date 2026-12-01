//! Distinct real roots of a rational polynomial, counted using a Sturm chain.
use crate::{
    Assumption, Domain, Error, Result, algebra,
    graph::{Graph, Id, Node, Rational},
};
use num_traits::{Signed, Zero};
use std::cmp::Ordering;

// Coefficients are stored in ascending order. The zero polynomial is empty.
type Coefficients = Vec<Rational>;

fn derivative(p: &[Rational]) -> Coefficients {
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(degree, c)| c * Rational::from_integer(degree.into()))
        .collect()
}

fn negative_remainder(a: &[Rational], b: &[Rational]) -> Result<Coefficients> {
    let mut rem = a.to_vec();
    while rem.len() >= b.len() {
        let shift = rem.len() - b.len();
        let scale = &rem[rem.len() - 1] / &b[b.len() - 1];
        for (c, divisor) in rem[shift..].iter_mut().zip(b) {
            *c -= &scale * divisor;
            if c.numer().bits() > 4096 || c.denom().bits() > 4096 {
                return Err(Error::Limit);
            }
        }
        while rem.last().is_some_and(Zero::is_zero) {
            rem.pop();
        }
    }
    // A positive normalization preserves all sign variations.
    if let Some(leading) = rem.last() {
        let divisor = -leading.abs();
        for c in &mut rem {
            *c /= &divisor;
        }
    }
    Ok(rem)
}

#[derive(Clone, Copy)]
enum Boundary<'a> {
    MinusInfinity,
    PlusInfinity,
    LeftOf(&'a Rational),
    RightOf(&'a Rational),
}

impl Boundary<'_> {
    fn sign(self, p: &[Rational]) -> Ordering {
        let x = match self {
            Self::LeftOf(x) | Self::RightOf(x) => x,
            Self::MinusInfinity | Self::PlusInfinity => {
                let sign = p[p.len() - 1].cmp(&Rational::zero());
                return if matches!(self, Self::MinusInfinity) && p.len().is_multiple_of(2) {
                    sign.reverse()
                } else {
                    sign
                };
            }
        };
        // At a root use the first nonzero Taylor coefficient. This also
        // handles endpoints common to every member of a nonsquarefree chain.
        let mut coefficients = std::borrow::Cow::Borrowed(p);
        let mut odd = false;
        loop {
            let value = coefficients
                .iter()
                .rev()
                .fold(Rational::zero(), |v, c| v * x + c);
            if !value.is_zero() {
                let sign = value.cmp(&Rational::zero());
                return if odd && matches!(self, Self::LeftOf(_)) {
                    sign.reverse()
                } else {
                    sign
                };
            }
            coefficients = std::borrow::Cow::Owned(derivative(&coefficients));
            odd = !odd;
        }
    }

    fn variations(self, chain: &[Coefficients]) -> i64 {
        let mut signs = chain.iter().map(|p| self.sign(p));
        let mut previous = signs.next();
        let mut count = 0;
        for sign in signs {
            count += i64::from(previous.is_some_and(|s| s != sign));
            previous = Some(sign);
        }
        count
    }
}

pub(crate) fn count(
    graph: &mut Graph,
    root: Id,
    variable: &str,
    assumption: &Assumption,
) -> Result<i64> {
    use Boundary::*;
    let zero = Rational::zero();
    let (lower, upper) = match &assumption.domain {
        Domain::Complex => {
            return Err(Error::Unsupported(
                "root count requires a real domain".into(),
            ));
        }
        Domain::Real | Domain::Unspecified => (MinusInfinity, PlusInfinity),
        Domain::Negative => (MinusInfinity, LeftOf(&zero)),
        Domain::Nonpositive => (MinusInfinity, RightOf(&zero)),
        Domain::Positive => (RightOf(&zero), PlusInfinity),
        Domain::Nonnegative => (LeftOf(&zero), PlusInfinity),
        Domain::Interval(i) => (
            i.lower_bound().map_or(
                MinusInfinity,
                |(x, closed)| if closed { LeftOf(x) } else { RightOf(x) },
            ),
            i.upper_bound().map_or(
                PlusInfinity,
                |(x, closed)| if closed { RightOf(x) } else { LeftOf(x) },
            ),
        ),
    };
    let Node::Equation(left, right) = graph.nodes[root] else {
        return Err(Error::Unsupported("root count requires an equation".into()));
    };
    let difference = graph.intern(Node::Sub(left, right))?;
    let mut polynomial = algebra::bounded_polynomial(graph, difference, variable)?;
    polynomial.retain(|_, c| !c.is_zero());
    let Some(&degree) = polynomial.keys().next_back() else {
        if let Domain::Interval(i) = &assumption.domain
            && let Some(x) = i.singleton()
        {
            return Ok(i64::from(!assumption.nonzero || !x.is_zero()));
        }
        return Err(Error::Unsupported(
            "identity has infinitely many real roots".into(),
        ));
    };
    if degree == 0 {
        return Ok(0);
    }
    let mut p = vec![zero.clone(); degree as usize + 1];
    for (i, c) in polynomial {
        p[i as usize] = c;
    }
    let zero_root = p[0].is_zero();
    let dp = derivative(&p);
    let mut chain = vec![p, dp];
    loop {
        let n = chain.len();
        let remainder = negative_remainder(&chain[n - 2], &chain[n - 1])?;
        if remainder.is_empty() {
            break;
        }
        chain.push(remainder);
    }
    let mut count = lower.variations(&chain) - upper.variations(&chain);
    // The sign/interval domain might already exclude zero.
    if assumption.nonzero && zero_root {
        let within_domain = match &assumption.domain {
            Domain::Positive | Domain::Negative => false,
            Domain::Interval(i) => i.accepts(|bound| zero.cmp(bound)),
            _ => true,
        };
        count -= i64::from(within_domain);
    }
    Ok(count)
}
