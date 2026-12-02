//! Exact counting and isolation of distinct real roots using a shared rational Sturm chain.
use crate::{
    Assumption, Domain, Error, Result, algebra,
    graph::{Graph, Id, Node, Rational},
};
use num_traits::{One, Signed, Zero};
use std::cmp::Ordering;

// Coefficients are stored in ascending order. The zero polynomial is empty.
type Coefficients = Vec<Rational>;

// Horner evaluation with an unreduced numerator and positive denominator.
// Only the sign is needed. Avoid a large integer GCD at every multiply/add.
fn sign_at(p: &[Rational], x: &Rational) -> Ordering {
    let Some((leading, rest)) = p.split_last() else {
        return Ordering::Equal;
    };
    let mut numerator = leading.numer().clone();
    let mut denominator = leading.denom().clone();
    for coefficient in rest.iter().rev() {
        denominator *= x.denom();
        numerator =
            numerator * x.numer() * coefficient.denom() + &denominator * coefficient.numer();
        denominator *= coefficient.denom();
    }
    numerator.cmp(&num_bigint::BigInt::zero())
}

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
            let sign = sign_at(&coefficients, x);
            if !sign.is_eq() {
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

/// An empty chain represents the zero polynomial. A nonzero constant has one member.
fn sturm_chain(graph: &mut Graph, root: Id, variable: &str) -> Result<Vec<Coefficients>> {
    let Node::Equation(left, right) = graph.nodes[root] else {
        return Err(Error::Unsupported(
            "real root operations require an equation".into(),
        ));
    };
    let difference = graph.intern(Node::Sub(left, right))?;
    let mut polynomial = algebra::bounded_polynomial(graph, difference, variable)?;
    polynomial.retain(|_, c| !c.is_zero());
    let Some(&degree) = polynomial.keys().next_back() else {
        return Ok(Vec::new());
    };
    let mut p = vec![Rational::zero(); degree as usize + 1];
    for (i, c) in polynomial {
        p[i as usize] = c;
    }
    if degree == 0 {
        return Ok(vec![p]);
    }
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
    Ok(chain)
}

type Bound<'a> = Option<(&'a Rational, bool)>;

fn domain_bounds<'a>(domain: &'a Domain, zero: &'a Rational) -> Result<(Bound<'a>, Bound<'a>)> {
    Ok(match domain {
        Domain::Complex => {
            return Err(Error::Unsupported(
                "real roots require a real domain".into(),
            ));
        }
        Domain::Real | Domain::Unspecified => (None, None),
        Domain::Negative => (None, Some((zero, false))),
        Domain::Nonpositive => (None, Some((zero, true))),
        Domain::Positive => (Some((zero, false)), None),
        Domain::Nonnegative => (Some((zero, true)), None),
        Domain::Interval(i) => (i.lower_bound(), i.upper_bound()),
    })
}

fn identity_point(assumption: &Assumption) -> Result<Option<&Rational>> {
    if let Domain::Interval(i) = &assumption.domain
        && let Some(x) = i.singleton()
    {
        Ok((!assumption.nonzero || !x.is_zero()).then_some(x))
    } else {
        Err(Error::Unsupported(
            "identity has infinitely many real roots".into(),
        ))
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
    let (lo, hi) = domain_bounds(&assumption.domain, &zero)?;
    let chain = sturm_chain(graph, root, variable)?;
    if chain.is_empty() {
        return Ok(i64::from(identity_point(assumption)?.is_some()));
    }
    let lower = lo.map_or(
        MinusInfinity,
        |(x, closed)| if closed { LeftOf(x) } else { RightOf(x) },
    );
    let upper = hi.map_or(
        PlusInfinity,
        |(x, closed)| if closed { RightOf(x) } else { LeftOf(x) },
    );
    let mut count = lower.variations(&chain) - upper.variations(&chain);
    if assumption.nonzero
        && chain[0][0].is_zero()
        && lo.is_none_or(|(x, closed)| x < &zero || closed && x == &zero)
        && hi.is_none_or(|(x, closed)| x > &zero || closed && x == &zero)
    {
        count -= 1;
    }
    Ok(count)
}

/// Parse the optional tolerance without passing through binary floating point.
pub(crate) fn requested_width(operation: &str, literal: Option<&str>) -> Result<Option<Rational>> {
    let Some(text) = literal else {
        return Ok(None);
    };
    if operation != "isolate_real_roots"
        || text.len() > 120
        || text.is_empty()
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'/'))
    {
        return Err(Error::InvalidRootWidth);
    }
    let width = crate::interval::endpoint(text).map_err(|_| Error::InvalidRootWidth)?;
    if !width.is_positive() {
        return Err(Error::InvalidRootWidth);
    }
    Ok(Some(width))
}

/// Each pair denotes an open interval or, for equal endpoints, an exact singleton.
pub(crate) fn isolate(
    graph: &mut Graph,
    root: Id,
    variable: &str,
    assumption: &Assumption,
    max_width: &Rational,
) -> Result<Id> {
    let zero = Rational::zero();
    let (lower, upper) = domain_bounds(&assumption.domain, &zero)?;
    let chain = sturm_chain(graph, root, variable)?;
    let mut intervals = Vec::new();
    if chain.is_empty() {
        if let Some(point) = identity_point(assumption)? {
            intervals.push([point.clone(), point.clone()]);
        }
    } else if chain.len() > 1 {
        intervals = isolate_chain(&chain, assumption, lower, upper, max_width)?;
    }
    intervals.sort();
    let bounds = intervals
        .into_iter()
        .map(|[a, b]| Ok([graph.rat(a)?, graph.rat(b)?]))
        .collect::<Result<_>>()?;
    graph.intern(Node::RootIntervals(bounds))
}

fn isolate_chain(
    chain: &[Coefficients],
    assumption: &Assumption,
    lower: Bound,
    upper: Bound,
    max_width: &Rational,
) -> Result<Vec<[Rational; 2]>> {
    use Boundary::{LeftOf, RightOf};
    let mut intervals = Vec::new();
    let zero = Rational::zero();
    let polynomial = &chain[0];
    let (leading, rest) = polynomial
        .split_last()
        .expect("nonzero leading coefficient");
    // Strict integer Cauchy bound. Finite domain endpoints can only narrow it.
    let bound = rest
        .iter()
        .map(|c| (c / leading).abs())
        .max()
        .unwrap_or_default()
        .ceil()
        + Rational::one();
    let lo = lower.map_or_else(|| -&bound, |(x, _)| x.clone().max(-&bound));
    let hi = upper.map_or_else(|| bound.clone(), |(x, _)| x.clone().min(bound.clone()));
    if lo > hi {
        return Ok(intervals);
    }
    let mut cuts = vec![lo.clone()];
    if lo < zero && zero < hi && (assumption.nonzero || polynomial[0].is_zero()) {
        cuts.push(zero);
    }
    if lo < hi {
        cuts.push(hi);
    }
    let is_root = |x: &Rational| sign_at(polynomial, x).is_eq();
    for x in &cuts {
        if assumption.accepts_exact(|bound| x.cmp(bound)) && is_root(x) {
            intervals.push([x.clone(), x.clone()]);
        }
    }

    // Store the variations on the inside of each open interval. Adjacent
    // intervals may share an excluded endpoint without sharing a root.
    let mut pending = Vec::new();
    for pair in cuts.windows(2) {
        pending.push((
            pair[0].clone(),
            pair[1].clone(),
            RightOf(&pair[0]).variations(chain),
            LeftOf(&pair[1]).variations(chain),
        ));
    }
    let mut remaining_splits = 1024;
    while let Some((a, b, left, right)) = pending.pop() {
        if left == right {
            continue;
        }
        if left - right == 1 {
            intervals.push(refine_one(chain, a, b, max_width, &mut remaining_splits)?);
            continue;
        }
        let mid = bisect(&a, &b, &mut remaining_splits)?;
        let before = LeftOf(&mid).variations(chain);
        // Sturm variations drop by one at each distinct real root.
        let after = if is_root(&mid) {
            intervals.push([mid.clone(), mid.clone()]);
            before - 1
        } else {
            before
        };
        pending.push((a, mid.clone(), left, before));
        pending.push((mid, b, after, right));
    }
    Ok(intervals)
}

fn bisect(a: &Rational, b: &Rational, remaining: &mut usize) -> Result<Rational> {
    *remaining = remaining.checked_sub(1).ok_or(Error::RootIsolationLimit)?;
    Ok((a + b) / Rational::from_integer(2.into()))
}

/// The last Sturm polynomial is proportional to gcd(p, p'). The sign of
/// p/gcd changes at every distinct root, including roots of even multiplicity.
/// Once an open interval contains just one root, we only need those two signs.
fn refine_one(
    chain: &[Coefficients],
    mut a: Rational,
    mut b: Rational,
    max_width: &Rational,
    remaining: &mut usize,
) -> Result<[Rational; 2]> {
    let polynomial = &chain[0];
    let gcd = &chain[chain.len() - 1];
    if &b - &a > *max_width {
        let left = Boundary::RightOf(&a);
        let left_positive = left.sign(polynomial) == left.sign(gcd);
        while &b - &a > *max_width {
            let mid = bisect(&a, &b, remaining)?;
            let sign = sign_at(polynomial, &mid);
            if sign.is_eq() {
                return Ok([mid.clone(), mid]);
            }
            let mid_positive = sign == sign_at(gcd, &mid);
            if mid_positive == left_positive {
                a = mid;
            } else {
                b = mid;
            }
        }
    }
    Ok([a, b])
}
