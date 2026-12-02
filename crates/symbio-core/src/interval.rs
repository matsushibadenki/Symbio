//! Real intervals and half-lines with exact rational bounds.
use crate::{
    Error, Result,
    graph::{Rational, rat_text, rational},
};
use num_traits::{Signed, ToPrimitive};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, fmt, str::FromStr};

// Cache the accepted float64 limits once, so a surface grid can test each sample
// without rounding its endpoints or allocating a rational for every vertex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RationalInterval {
    lower: Option<Rational>,
    upper: Option<Rational>,
    lower_closed: bool,
    upper_closed: bool,
    sample_min_bits: u64,
    sample_max_bits: u64,
}

impl RationalInterval {
    pub(crate) fn accepts(&self, compare: impl Fn(&Rational) -> Ordering) -> bool {
        self.lower.as_ref().is_none_or(|bound| {
            let order = compare(bound);
            order.is_gt() || self.lower_closed && order.is_eq()
        }) && self.upper.as_ref().is_none_or(|bound| {
            let order = compare(bound);
            order.is_lt() || self.upper_closed && order.is_eq()
        })
    }

    pub(crate) fn lower_bound(&self) -> Option<(&Rational, bool)> {
        self.lower.as_ref().map(|r| (r, self.lower_closed))
    }

    pub(crate) fn upper_bound(&self) -> Option<(&Rational, bool)> {
        self.upper.as_ref().map(|r| (r, self.upper_closed))
    }

    pub(crate) fn singleton(&self) -> Option<&Rational> {
        self.lower
            .as_ref()
            .filter(|value| Some(*value) == self.upper.as_ref())
    }

    pub(crate) fn nonnegative(&self) -> bool {
        self.lower
            .as_ref()
            .is_some_and(|bound| !bound.is_negative())
    }

    pub(crate) fn nonpositive(&self) -> bool {
        self.upper
            .as_ref()
            .is_some_and(|bound| !bound.is_positive())
    }

    pub(crate) fn accepts_sample(&self, value: f64) -> bool {
        value.is_finite()
            && f64::from_bits(self.sample_min_bits) <= value
            && value <= f64::from_bits(self.sample_max_bits)
    }
}

pub(crate) fn endpoint(text: &str) -> Result<Rational> {
    let normalized = text.trim().replace('−', "-");
    let text = normalized.as_str();
    if text.len() > 256 {
        return Err(Error::Limit);
    }
    if let Some((whole, fraction)) = text.split_once('.') {
        // Decimal inputs are converted exactly. Bound their size so the
        // canonical numerator/denominator string also fits the reader.
        let digits = whole.trim_start_matches(['-', '+']);
        if text.len() > 120
            || (digits.is_empty() && fraction.is_empty())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(Error::Invalid("interval endpoint".into()));
        }
        rational(&format!(
            "{whole}{fraction}/1{}",
            "0".repeat(fraction.len())
        ))
    } else {
        rational(text)
    }
}

fn bound(text: &str, closed: bool, lower: bool) -> Result<Option<Rational>> {
    let text = text.trim().replace('−', "-").to_ascii_lowercase();
    let infinity = if lower {
        matches!(text.as_str(), "-inf" | "-infinity" | "-∞")
    } else {
        matches!(
            text.strip_prefix('+').unwrap_or(&text),
            "inf" | "infinity" | "∞"
        )
    };
    if infinity && !closed {
        Ok(None)
    } else if infinity {
        Err(Error::Invalid("infinity must be an open endpoint".into()))
    } else {
        endpoint(&text).map(Some)
    }
}

fn float_limit(bound: Option<&Rational>, closed: bool, lower: bool) -> Result<u64> {
    let Some(endpoint) = bound else {
        return Ok(if lower {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
        .to_bits());
    };
    let nearest = endpoint.to_f64().ok_or(Error::Limit)?;
    let represented = Rational::from_float(nearest).ok_or(Error::Limit)?;
    let order = represented.cmp(endpoint);
    let value = if lower && (order.is_lt() || order.is_eq() && !closed) {
        nearest.next_up()
    } else if !lower && (order.is_gt() || order.is_eq() && !closed) {
        nearest.next_down()
    } else {
        nearest
    };
    Ok(value.to_bits())
}

impl FromStr for RationalInterval {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        if text.len() > 520 {
            return Err(Error::Limit);
        }
        let text = text.trim();
        let invalid = || Error::Invalid("rational interval".into());
        let (lower_closed, body) = text
            .strip_prefix('[')
            .map(|s| (true, s))
            .or_else(|| text.strip_prefix('(').map(|s| (false, s)))
            .ok_or_else(invalid)?;
        let (upper_closed, body) = body
            .strip_suffix(']')
            .map(|s| (true, s))
            .or_else(|| body.strip_suffix(')').map(|s| (false, s)))
            .ok_or_else(invalid)?;
        let (lower, upper) = body.split_once(',').ok_or_else(invalid)?;
        let lower = bound(lower, lower_closed, true)?;
        let upper = bound(upper, upper_closed, false)?;
        match (&lower, &upper) {
            (None, None) => return Err(invalid()),
            (Some(lo), Some(hi)) if lo > hi || (lo == hi && !(lower_closed && upper_closed)) => {
                return Err(invalid());
            }
            _ => {}
        }

        Ok(Self {
            sample_min_bits: float_limit(lower.as_ref(), lower_closed, true)?,
            sample_max_bits: float_limit(upper.as_ref(), upper_closed, false)?,
            lower,
            upper,
            lower_closed,
            upper_closed,
        })
    }
}

impl fmt::Display for RationalInterval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}, {}{}",
            if self.lower_closed { '[' } else { '(' },
            self.lower
                .as_ref()
                .map(rat_text)
                .unwrap_or_else(|| "-∞".into()),
            self.upper
                .as_ref()
                .map(rat_text)
                .unwrap_or_else(|| "∞".into()),
            if self.upper_closed { ']' } else { ')' }
        )
    }
}

impl TryFrom<String> for RationalInterval {
    type Error = Error;
    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}
impl From<RationalInterval> for String {
    fn from(value: RationalInterval) -> Self {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_lines_validate_and_round_trip_exact_bounds() {
        for (source, canonical) in [("[0.1, +inf)", "[1/10, ∞)"), ("(−∞, -0.125)", "(-∞, -1/8)")]
        {
            let interval: RationalInterval = source.parse().unwrap();
            assert_eq!(interval.to_string(), canonical);
            assert_eq!(canonical.parse::<RationalInterval>().unwrap(), interval);
            assert!(!interval.accepts_sample(f64::INFINITY));
            assert!(!interval.accepts_sample(f64::NEG_INFINITY));
        }
        let bound: RationalInterval = "(-inf, 0.1]".parse().unwrap();
        assert!(!bound.accepts_sample(0.1));
        assert!(bound.accepts_sample(0.1_f64.next_down()));
        for source in [
            "[-∞, 2]",
            "[1, inf]",
            "(inf, 1)",
            "(1, -inf)",
            "(-inf, inf)",
        ] {
            assert!(source.parse::<RationalInterval>().is_err(), "{source}");
        }
    }

    #[test]
    fn float_grid_respects_exact_endpoints() {
        let x = 0.1_f64; // strictly greater than the exact decimal 1/10
        let right: RationalInterval = "(0.1, 1]".parse().unwrap();
        let left: RationalInterval = "[0, 0.1]".parse().unwrap();
        assert!(right.accepts_sample(x));
        assert!(!left.accepts_sample(x));
        assert!(!right.accepts_sample(x.next_down()));
        assert!(left.accepts_sample(x.next_down()));
        assert_eq!(right.to_string(), "(1/10, 1]");
        let point: RationalInterval = "[1/10, 1/10]".parse().unwrap();
        assert!(!point.accepts_sample(x) && !point.accepts_sample(x.next_down()));
    }
}
