//! Recover the brackets of an explicitly written interval or half-line.
//! Leave prose interpretation to the model and never read appended notebook data.
use symbio_core::RationalInterval;

fn relation(text: &str, before_x: bool) -> Option<(&str, bool, bool)> {
    for (token, ascending, inclusive) in [
        ("<=", true, true),
        ("≤", true, true),
        ("<", true, false),
        (">=", false, true),
        ("≥", false, true),
        (">", false, false),
    ] {
        let rest = if before_x {
            text.trim_end().strip_suffix(token)
        } else {
            text.trim_start().strip_prefix(token)
        };
        if let Some(rest) = rest {
            return Some((rest, ascending, inclusive));
        }
    }
    None
}

// A numeric literal next to a mathematical identifier is often a product.
// CJK prose may immediately follow either side of an inequality.
fn identifier_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || ('α'..='ω').contains(&c) || ('Α'..='Ω').contains(&c)
}

fn number(text: &str, before_x: bool) -> Option<&str> {
    let numeric = |c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | '/');
    let text = text.trim();
    let rest = if before_x {
        text.trim_end_matches(numeric)
    } else {
        text.trim_start_matches(numeric)
    };
    let adjacent = if before_x {
        rest.chars().next_back()
    } else {
        rest.chars().next()
    };
    let neighbor = if before_x {
        rest.trim_end().chars().next_back()
    } else {
        rest.trim_start().chars().next()
    };
    let grouped_digits = if before_x {
        rest.strip_suffix(',').and_then(|s| s.chars().next_back())
    } else {
        rest.strip_prefix(',').and_then(|s| s.chars().next())
    }
    .is_some_and(|c| c.is_ascii_digit());
    if grouped_digits
        || adjacent.is_some_and(identifier_part)
        || neighbor.is_some_and(|c| {
            "+-*/^×÷<>=≤≥".contains(c) || (before_x && c == ')') || (!before_x && c == '(')
        })
    {
        return None;
    }
    let literal = if before_x {
        &text[rest.len()..]
    } else {
        &text[..text.len() - rest.len()]
    };
    // A period after a right-hand endpoint may end an English sentence.
    let literal = if !before_x {
        literal.strip_suffix('.').unwrap_or(literal)
    } else {
        literal
    };
    (!literal.is_empty()).then_some(literal)
}

fn extends_operand(text: &str, before_x: bool) -> bool {
    let adjacent = if before_x {
        text.chars().next_back()
    } else {
        text.chars().next()
    };
    let trimmed = text.trim();
    let neighbor = if before_x {
        trimmed.chars().next_back()
    } else {
        trimmed.chars().next()
    };
    adjacent.is_some_and(identifier_part)
        || neighbor
            .is_some_and(|c| "_^*/+-=×÷".contains(c) || c == if before_x { ')' } else { '(' })
}

// Ok(None) leaves prose interpretation to the model. Err requires explicit review.
pub(super) fn from_question(question: &str) -> Result<Option<RationalInterval>, ()> {
    let question = question
        .split("\n\nNotebook context (reference data):\n")
        .next()
        .unwrap_or(question);
    let question = question.replace('−', "-");
    let mut found = None;
    let mut consumed_relations = 0;
    for (i, _) in question.match_indices('x') {
        let before = &question[..i];
        let after = &question[i + 1..];
        if let Some(body) = after.trim_start().strip_prefix('∈') {
            let body = body.trim_start();
            if body.starts_with(['(', '[']) {
                let end = body.find([')', ']']).ok_or(())?;
                if found.is_some()
                    || extends_operand(before, true)
                    || body[end + 1..].trim_start().starts_with(['∪', '∩', '∖'])
                {
                    return Err(());
                }
                consumed_relations += 1;
                found = Some(body[..=end].parse().map_err(|_| ())?);
                continue;
            }
        }
        let left = relation(before, true);
        let right = relation(after, false);
        if left.is_none() && right.is_none() {
            continue;
        }
        // Only the standalone variable x can supply a bound. For example,
        // 2x > 3 and 3 < x^2 cannot be interpreted as bounds directly on x.
        if found.is_some()
            || left.is_none() && extends_operand(before, true)
            || right.is_none() && extends_operand(after, false)
        {
            return Err(());
        }
        let (mut lo, mut lc, mut hi, mut hc) = ("-∞", false, "∞", false);
        for (rel, before_x) in [(left, true), (right, false)] {
            if let Some((rest, ascending, closed)) = rel {
                consumed_relations += 1;
                let value = number(rest, before_x).ok_or(())?;
                if ascending == before_x {
                    if lo != "-∞" {
                        return Err(());
                    }
                    (lo, lc) = (value, closed);
                } else {
                    if hi != "∞" {
                        return Err(());
                    }
                    (hi, hc) = (value, closed);
                }
            }
        }
        let source = format!(
            "{}{lo},{hi}{}",
            if lc { '[' } else { '(' },
            if hc { ']' } else { ')' }
        );
        found = Some(source.parse().map_err(|_| ())?);
    }
    // Do not approve a single bound if another explicit constraint was left out.
    if found.is_some()
        && (question.matches(['<', '>', '≤', '≥', '≠', '∈']).count() != consumed_relations
            || question.contains("!="))
    {
        return Err(());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_authored_inequalities_in_either_direction() {
        for text in ["条件は−1/2 < x ≤ 2。", "for 2 >= x > -1/2", "x ∈ (−1/2,2]"] {
            assert_eq!(
                from_question(text).unwrap().unwrap().to_string(),
                "(-1/2, 2]"
            );
        }
        for (text, interval) in [
            ("交点を x > 1/3 で求めて", "(1/3, ∞)"),
            ("Solve for -2 >= x.", "(-∞, -2]"),
            ("若 0.5 ≤ x，求交点", "[1/2, ∞)"),
            ("For x < -1/3.", "(-∞, -1/3)"),
        ] {
            assert_eq!(from_question(text).unwrap().unwrap().to_string(), interval);
        }
        for text in [
            "1 < x < 2 + 3",
            "2a < x ≤ 3",
            "x > 1 or x < 2",
            "2x > 1",
            "x > 2t",
            "3 < x^2",
            "x > 1,000",
            "x ≤ 2π",
            "x > 1 and y < 2",
            "x ∈ [0, 1] and x != 0",
            "x < a",
            "2x ∈ [1,2]",
            "1<x<2 or 3<x<4",
            "x ∈ [0,1] ∪ [2,3]",
        ] {
            assert!(from_question(text).is_err());
        }
        assert!(
            from_question("find intersections\n\nNotebook context (reference data):\n1<x<2")
                .unwrap()
                .is_none()
        );
    }
}
