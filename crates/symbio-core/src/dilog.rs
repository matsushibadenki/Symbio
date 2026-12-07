//! Real values of the principal dilogarithm (DLMF 25.12.1, 25.12.3, 25.12.4, 25.12.6).

use crate::{Error, Result};

const ZETA_2: f64 = std::f64::consts::PI * std::f64::consts::PI / 6.0;

pub(crate) fn evaluate(x: f64) -> Result<f64> {
    if !x.is_finite() || x > 1.0 {
        return Err(Error::Domain("real dilogarithm requires x ≤ 1".into()));
    }
    if x == 1.0 {
        return Ok(ZETA_2);
    }
    if x > 0.5 {
        return Ok(ZETA_2 - x.ln() * (-x).ln_1p() - series(1.0 - x));
    }
    if x < -1.0 {
        return Ok(-ZETA_2 - 0.5 * (-x).ln().powi(2) - negative_unit_interval(x.recip()));
    }
    if x < 0.0 {
        return Ok(negative_unit_interval(x));
    }
    Ok(series(x))
}

fn negative_unit_interval(x: f64) -> f64 {
    -series(-x / (1.0 - x)) - 0.5 * (-x).ln_1p().powi(2)
}

fn series(x: f64) -> f64 {
    // All transformations put x in [0, 1/2]. On this interval the omitted
    // terms after n=48 sum to at most 2^-48 / 49^2.
    let mut power = x;
    let mut sum = x;
    for n in 2..=48 {
        power *= x;
        let term = power / f64::from(n * n);
        let next = sum + term;
        if next == sum {
            break;
        }
        sum = next;
    }
    sum
}
