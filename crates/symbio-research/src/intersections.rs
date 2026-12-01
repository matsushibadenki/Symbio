//! The local model extracts two functions. Only the scratch kernel computes coordinates.
mod written_range;
use super::{Evidence, Report};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use symbio_core::{Assumption, Domain, ENGINE, Error, algebra, graph::Node, structured};

pub(super) fn request(model: &str, prompt: &str) -> Value {
    json!({
        "model":model, "temperature":0, "max_tokens":512,
        "messages":[
            {"role":"system","content":"Extract the two curves y=f(x) and y=g(x) from the question. Return only their right-hand sides as mathematical LaTeX strings, without dollar signs, equations, labels or solutions. Extract the condition on x as well: real for unrestricted real x, positive for x>0, nonnegative for x>=0, negative for x<0, nonpositive for x<=0, nonzero for x!=0. For a rational interval or a one-sided rational bound on x use condition interval and write bracket notation, e.g. (-1, 2] for -1<x<=2, [1/3, inf) for x>=1/3, or (-inf, -2) for x < -2. Square brackets include their endpoint and parentheses exclude it. Use an empty interval string for all other conditions. Use unsupported for every other constraint (including unions, restrictions on y or unclear conditions). Do not drop restrictions. For missing curves use empty strings."},
            {"role":"user","content":"Find the intersections of y=3x and y=5 for x>0."},
            {"role":"assistant","content":r#"{"first":"3x","second":"5","condition":"positive","interval":""}"#},
            {"role":"user","content":"Find intersections of y=x^2 and y=1 for -1 <= x < 2/3."},
            {"role":"assistant","content":r#"{"first":"x^2","second":"1","condition":"interval","interval":"[-1, 2/3)"}"#},
            {"role":"user","content":"y=x^2 と y=4 の交点を x > 1/2 の範囲で求めてください。"},
            {"role":"assistant","content":r#"{"first":"x^2","second":"4","condition":"interval","interval":"(1/2, inf)"}"#},
            {"role":"user","content":"Find the intersections of y=x^2 and y=9 for x <= -1."},
            {"role":"assistant","content":r#"{"first":"x^2","second":"9","condition":"interval","interval":"(-inf, -1]"}"#},
            {"role":"user","content":prompt}
        ],
        "response_format":{"type":"json_schema","json_schema":{"name":"curves","strict":true,
            "schema":{"type":"object","additionalProperties":false,"required":["first","second","condition","interval"],
                "properties":{"first":{"type":"string"},"second":{"type":"string"},"condition":{"type":"string","enum":["real","positive","nonnegative","negative","nonpositive","nonzero","interval","unsupported"]},"interval":{"type":"string"}}}}}
    })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Condition {
    Real,
    Positive,
    Nonnegative,
    Negative,
    Nonpositive,
    Nonzero,
    Interval,
    Unsupported,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntersectionDraft {
    first: String,
    second: String,
    condition: Condition,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    interval: String,
}

pub(super) fn report(content: &str, question: &str) -> super::Result<Report> {
    let mut draft: IntersectionDraft =
        serde_json::from_str(content).map_err(|_| "invalid_research_response")?;
    match written_range::from_question(question) {
        Ok(Some(range)) if matches!(draft.condition, Condition::Interval) => {
            draft.interval = range.to_string();
        }
        Ok(Some(range))
            if draft.interval.is_empty()
                && matches!(
                    (&draft.condition, range.to_string().as_str()),
                    (Condition::Positive, "(0, ∞)")
                        | (Condition::Nonnegative, "[0, ∞)")
                        | (Condition::Negative, "(-∞, 0)")
                        | (Condition::Nonpositive, "(-∞, 0]")
                ) => {}
        Ok(None) => {}
        _ => {
            draft.condition = Condition::Unsupported;
            draft.interval.clear();
        }
    }
    Ok(Report {
        answer: String::new(),
        evidence: vec![review_intersections(draft)],
    })
}

impl IntersectionDraft {
    fn assumption(&self) -> Result<Assumption, &'static str> {
        if !self.interval.is_empty() && !matches!(self.condition, Condition::Interval) {
            return Err("interval_condition_mismatch");
        }
        let domain = match self.condition {
            Condition::Positive => Domain::Positive,
            Condition::Nonnegative => Domain::Nonnegative,
            Condition::Negative => Domain::Negative,
            Condition::Nonpositive => Domain::Nonpositive,
            Condition::Interval => {
                Domain::Interval(self.interval.parse().map_err(|_| "invalid_interval")?)
            }
            Condition::Real | Condition::Nonzero => Domain::Real,
            Condition::Unsupported => return Err("research_condition_unsupported"),
        };
        Ok(Assumption {
            domain,
            nonzero: matches!(self.condition, Condition::Nonzero),
            ..Default::default()
        })
    }
}

pub fn review_intersections(draft: IntersectionDraft) -> Evidence {
    let outcome = draft.assumption().and_then(|assumption| {
        if [&draft.first, &draft.second]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 900)
        {
            return Err("research_curves_required");
        }
        solve(&draft, assumption).map_err(|error| error.code())
    });
    let (mut arguments, result) = outcome.unwrap_or_else(|code| {
        (
            json!({}),
            json!({"ok":false,"engine":ENGINE,"error":{"code":code}}),
        )
    });
    arguments["draft"] = json!(draft);
    Evidence {
        tool: "math_intersections".into(),
        arguments,
        result,
    }
}

fn solve(
    curves: &IntersectionDraft,
    assumption: Assumption,
) -> symbio_core::Result<(Value, Value)> {
    // Validate the two original inputs independently before constructing the equation.
    let mut parsed = symbio_core::graph::Graph::default();
    for source in [&curves.first, &curves.second] {
        let root = symbio_core::latex::parse(&mut parsed, source)?;
        algebra::polynomial(&parsed, root, "x", 0)?;
    }
    let source = format!("({})=({})", curves.first, curves.second);
    let (core, cell) = super::scratch::solve_intersection(source.clone(), assumption)?;
    let mut graph = core.project().graph.clone();
    let Some(Node::Solutions { values, .. }) = cell
        .cell
        .output
        .as_ref()
        .and_then(|o| o.root)
        .map(|id| graph.nodes[id].clone())
    else {
        return Err(Error::Unsupported(
            "finite intersection list unavailable".into(),
        ));
    };
    let Node::Equation(lhs, _) = graph.nodes[cell.cell.root] else {
        return Err(Error::Invalid("equation".into()));
    };
    let assumptions = &core.project().current().assumptions;
    let mut points = Vec::new();
    for x in values {
        let y = structured::substitute(&mut graph, lhs, "x", x)?;
        let y = algebra::simplify(&mut graph, y, assumptions)?;
        points.push(json!({"x":graph.text(x),"y":graph.text(y),"x_mathml":graph.mathml(x),"y_mathml":graph.mathml(y)}));
    }
    let result =
        json!({"ok":true,"engine":ENGINE,"points":points,"cell":cell,"seg":core.inspect(1)?});
    Ok((json!({"source":source,"assumptions":assumptions}), result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn return_exact_points_and_keep_unsupported_questions_out_of_the_notebook() {
        let report = report(r#"{"first":"x^2","second":"x+2","condition":"real"}"#, "").unwrap();
        let r = &report.evidence[0].result;
        let points: Vec<_> = r["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["x"].as_str().unwrap(), p["y"].as_str().unwrap()))
            .collect();
        assert_eq!(points, [("-1", "1"), ("2", "4")]);
        assert_eq!(r["cell"]["output"]["precision"], "exact");
        assert_eq!(
            super::report(r#"{"first":"1/x","second":"0","condition":"real"}"#, "")
                .unwrap()
                .evidence[0]
                .result["ok"],
            false
        );
        assert_eq!(
            super::report(r#"{"first":"x","second":"x","condition":"real"}"#, "")
                .unwrap()
                .evidence[0]
                .result["ok"],
            false
        );
        assert!(
            super::report(r#"{"first":"x^2","second":"-1","condition":"real"}"#, "")
                .unwrap()
                .evidence[0]
                .result["points"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn review_recomputes_with_the_selected_condition() {
        for (first, second, condition, expected) in [
            ("x^2", "x+2", "positive", vec!["2"]),
            ("x^2", "x", "nonnegative", vec!["0", "1"]),
            ("x^2", "x", "nonzero", vec!["1"]),
            ("x^2", "x", "positive", vec!["1"]),
            ("x^2", "x+2", "negative", vec!["-1"]),
            ("x^2", "-x", "negative", vec!["-1"]),
            ("x^2", "-x", "nonpositive", vec!["-1", "0"]),
            ("x^2", "0", "negative", vec![]),
            ("x^2", "0", "nonpositive", vec!["0"]),
            ("x^2", "0", "nonnegative", vec!["0"]),
            ("x^2", "0", "positive", vec![]),
            ("-x^2", "-2", "positive", vec!["((0 - sqrt(8)) / -2)"]),
        ] {
            let draft = json!({ "first":first, "second":second, "condition":condition });
            let e = review_intersections(serde_json::from_value(draft.clone()).unwrap());
            assert_eq!(e.arguments["draft"], draft);
            let points = e.result["points"].as_array().expect("exact point list");
            let xs: Vec<_> = points.iter().map(|p| p["x"].as_str().unwrap()).collect();
            assert_eq!(xs, expected, "{draft}");
            assert_eq!(
                e.arguments["assumptions"]["x"]["nonzero"],
                condition == "nonzero"
            );
            assert_eq!(
                e.arguments["assumptions"]["x"]["domain"],
                if condition == "nonzero" {
                    "real"
                } else {
                    condition
                }
            );
        }
    }

    #[test]
    fn compare_radicals_exactly_near_the_domain_boundary() {
        // Each pair of roots has the same sign. Even at this scale the tiny
        // root must be distinguished from zero without floating-point rounding.
        for (first, condition, count) in [
            ("x^2-100000000000000000000x+1", "positive", 2),
            ("x^2-100000000000000000000x+1", "nonpositive", 0),
            ("x^2+100000000000000000000x+1", "negative", 2),
            ("x^2+100000000000000000000x+1", "nonnegative", 0),
            ("x^2+100000000000000000000x+1", "nonzero", 2),
        ] {
            let draft = json!({"first": first, "second": "0", "condition":condition});
            let e = review_intersections(serde_json::from_value(draft).unwrap());
            assert_eq!(e.result["points"].as_array().unwrap().len(), count);
        }
    }

    #[test]
    fn unsupported_domain_remains_editable_and_has_no_approvable_equation() {
        let mut draft = json!({"first":"x^2","second":"x+2","condition":"unsupported"});
        let rejected = review_intersections(serde_json::from_value(draft.clone()).unwrap());
        assert_eq!(rejected.arguments["draft"], draft);
        assert!(rejected.arguments.get("source").is_none());
        assert_eq!(
            rejected.result["error"]["code"],
            "research_condition_unsupported"
        );
        draft["condition"] = json!("positive");
        let corrected = review_intersections(serde_json::from_value(draft).unwrap());
        assert_eq!(corrected.result["points"][0]["y"], "4");
        assert_eq!(corrected.result["points"].as_array().unwrap().len(), 1);
        assert!(report(r#"{"first":"x","second":"1"}"#, "").is_err());
    }
    fn bounded(first: &str, second: &str, interval: &str) -> Evidence {
        let draft =
            json!({"first":first,"second":second,"condition":"interval","interval":interval});
        review_intersections(serde_json::from_value(draft).unwrap())
    }

    #[test]
    fn intersection_inclusion_uses_exact_root_ordering() {
        for (interval, xs) in [
            ("[-1, 2]", vec!["-1", "2"]),
            ("(-1, 2]", vec!["2"]),
            ("[-1, 2)", vec!["-1"]),
            ("(-1,2)", vec![]),
            ("[2,2]", vec!["2"]),
            ("[2, inf)", vec!["2"]),
            ("(2, inf)", vec![]),
            ("(-inf, -1]", vec!["-1"]),
            ("(-inf, -1)", vec![]),
        ] {
            let e = bounded("x^2", "x+2", interval);
            let points = e.result["points"].as_array().unwrap();
            assert_eq!(
                points
                    .iter()
                    .map(|p| p["x"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                xs
            );
        }
        // The two bounds round to the same float64 on either side of sqrt(2).
        for (interval, count) in [
            ("(1.41421356237309504880168872420969807856, inf)", 1),
            ("(1.41421356237309504880168872420969807857, inf)", 0),
            ("(-inf, -1.41421356237309504880168872420969807856)", 1),
            ("(-inf, -1.41421356237309504880168872420969807857)", 0),
        ] {
            assert_eq!(
                bounded("x^2", "2", interval).result["points"]
                    .as_array()
                    .unwrap()
                    .len(),
                count
            );
        }
        let narrow =
            "(1.41421356237309504880168872420969807856, 1.41421356237309504880168872420969807857)";
        for (first, second) in [("x^2", "2"), ("-x^2", "-2")] {
            assert_eq!(
                bounded(first, second, narrow).result["points"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
        assert_eq!(
            bounded("2x", "1", "[0.5, 2/4]").result["points"][0]["x"],
            "1/2"
        );
        assert_eq!(
            bounded("x", "x", "[1/3,1/3]").result["points"][0]["y"],
            "1/3"
        );
    }

    #[test]
    fn written_inequality_preserves_the_open_endpoint_when_model_closes_both() {
        let report = report(
            r#"{"first":"x^2","second":"x+2","condition":"interval","interval":"[-1,2]"}"#,
            "交点を -1 < x ≤ 2 で求めてください。",
        )
        .unwrap();
        let e = &report.evidence[0];
        assert_eq!(
            e.arguments["assumptions"]["x"]["domain"]["interval"],
            "(-1, 2]"
        );
        assert_eq!(e.result["points"].as_array().unwrap().len(), 1);
        assert_eq!(e.result["points"][0]["y"], "4");
    }

    #[test]
    fn malformed_empty_and_conflicting_ranges_produce_no_approval() {
        for invalid in [
            "(1,1]",
            "[2,1]",
            "[1/0,2]",
            "[x,2]",
            "[-1,2",
            "[0,1] or [2,3]",
            "",
        ] {
            let e = bounded("x^2", "1", invalid);
            assert_eq!(e.result["error"]["code"], "invalid_interval", "{invalid}");
            assert!(e.arguments.get("source").is_none());
        }
        let e = report(
            r#"{"first":"x","second":"1","condition":"real","interval":"(0,1)"}"#,
            "",
        )
        .unwrap();
        assert_eq!(
            e.evidence[0].result["error"]["code"],
            "interval_condition_mismatch"
        );
    }
}
