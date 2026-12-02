use std::collections::BTreeMap;
use symbio_core::{
    graph::{Node, Rational},
    *,
};
fn core() -> AppCore {
    AppCore::new(Project::empty("Research contract").unwrap()).unwrap()
}
fn edit(c: &mut AppCore, command: Command) -> Snapshot {
    c.apply(Request {
        expected_revision: c.project().revision,
        actor: Actor::Human,
        command,
    })
    .unwrap()
}
fn define(c: &mut AppCore, name: &str, source: &str, latex: bool) -> u64 {
    let command = if latex {
        Command::DefineLatex {
            id: None,
            name: name.into(),
            source: source.into(),
        }
    } else {
        Command::Define {
            id: None,
            name: name.into(),
            source: source.into(),
        }
    };
    edit(c, command).selected.unwrap()
}
fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
fn substitute(c: &mut AppCore, id: u64, pairs: &[(&str, &str)]) -> Snapshot {
    edit(
        c,
        Command::Substitute {
            id,
            values: values(pairs),
        },
    )
}
fn output(c: &AppCore, id: u64) -> usize {
    c.project()
        .current()
        .cells
        .iter()
        .find(|x| x.id == id)
        .unwrap()
        .output
        .as_ref()
        .unwrap()
        .root
        .unwrap()
}
fn rejected(c: &mut AppCore, command: Command) -> Error {
    let before = serde_json::to_value(c.project()).unwrap();
    let error = c
        .apply(Request {
            expected_revision: c.project().revision,
            actor: Actor::Human,
            command,
        })
        .unwrap_err();
    assert_eq!(serde_json::to_value(c.project()).unwrap(), before);
    error
}
#[test]
fn symbolic_evaluation_is_not_substitution_and_partial_equations_remain_equations() {
    let mut c = core();
    let id = define(&mut c, "surface", "z=x^2-y^2", true);
    let before = c.snapshot().cells[0].result_text.clone();
    edit(
        &mut c,
        Command::Transform {
            max_width: None,
            id,
            operation: "compute".into(),
            variable: "x".into(),
            bindings: BTreeMap::new(),
        },
    );
    assert_eq!(c.snapshot().cells[0].result_text, before);
    let s = substitute(&mut c, id, &[("x", "2")]);
    let cell = &s.cells[0];
    assert_eq!(cell.cell.source, "z=x^2-y^2");
    assert_eq!(cell.parameters, ["x", "y"]);
    let mathml = cell.result_mathml.as_ref().unwrap();
    assert!(!mathml.contains("<mn>0</mn>"));
    assert!(mathml.find("<mn>4</mn>").unwrap() < mathml.find("<mi>y</mi>").unwrap());
    assert_eq!(cell.dependent_symbol.as_deref(), Some("z"));
    assert_eq!(cell.cell.output.as_ref().unwrap().precision, "exact");
    assert_eq!(cell.cell.output.as_ref().unwrap().trust, Trust::Symbolic);
    assert!(
        cell.cell
            .output
            .as_ref()
            .unwrap()
            .conditions
            .contains(&"x = 2".to_string())
    );
    let Node::Equation(left, right) = c.project().graph.nodes[output(&c, id)] else {
        panic!("equation lost")
    };
    assert!(matches!(&c.project().graph.nodes[left],Node::Symbol(s) if s=="z"));
    assert_eq!(
        c.project()
            .graph
            .numeric(right, &BTreeMap::from([("y".into(), 3.)]))
            .unwrap(),
        -5.
    );
    assert!(!c.project().graph.symbols(right).contains("x"));
}
#[test]
fn decimals_and_fractions_are_exact_and_small_rational_polynomials_match_independent_arithmetic() {
    let mut c = core();
    let id = define(&mut c, "f", "x^2+y", false);
    substitute(&mut c, id, &[("x", "0.1"), ("y", "1/3")]);
    assert_eq!(
        c.project().graph.value(output(&c, id)).unwrap(),
        Rational::new(103.into(), 300.into())
    );
    for numerator in -3..=3 {
        let mut c = core();
        let id = define(&mut c, "f", "(x+1)^2", false);
        substitute(&mut c, id, &[("x", &format!("{numerator}/3"))]);
        let expected = Rational::new((numerator + 3).into(), 3.into());
        assert_eq!(
            c.project().graph.value(output(&c, id)).unwrap(),
            &expected * &expected
        );
    }
}
#[test]
fn substitutions_preserve_reference_recipes_through_recalculation_undo_and_file_roundtrip() {
    let mut c = core();
    let a = define(&mut c, "a", "x^2", false);
    let b = define(&mut c, "b", "@a+y", false);
    substitute(&mut c, b, &[("x", "2")]);
    let result = |c: &AppCore| {
        c.project()
            .graph
            .numeric(output(c, b), &BTreeMap::from([("y".into(), 1.)]))
            .unwrap()
    };
    assert_eq!(result(&c), 5.);
    edit(
        &mut c,
        Command::Define {
            id: Some(a),
            name: "a".into(),
            source: "x^3".into(),
        },
    );
    assert_eq!(result(&c), 9.);
    edit(&mut c, Command::Undo);
    assert_eq!(result(&c), 5.);
    edit(&mut c, Command::Redo);
    assert_eq!(result(&c), 9.);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("research.symbio");
    {
        let mut store = ProjectStore::open(&path).unwrap();
        store.save(c.project()).unwrap();
    }
    let mut store = ProjectStore::open(&path).unwrap();
    let mut restored = AppCore::new(store.load().unwrap().unwrap()).unwrap();
    assert_eq!(
        restored.project().current().cells[1]
            .calculation
            .as_ref()
            .unwrap()
            .exact_bindings,
        values(&[("x", "2")])
    );
    edit(
        &mut restored,
        Command::Define {
            id: Some(a),
            name: "a".into(),
            source: "x^4".into(),
        },
    );
    assert_eq!(result(&restored), 17.);
}
#[test]
fn singular_values_assumptions_and_unknown_keys_are_rejected_atomically() {
    let mut c = core();
    let id = define(&mut c, "f", "x/x", false);
    assert!(matches!(
        rejected(
            &mut c,
            Command::Substitute {
                id,
                values: values(&[("x", "0")])
            }
        ),
        Error::Domain(_)
    ));
    rejected(
        &mut c,
        Command::Substitute {
            id,
            values: values(&[("x", "1/0")]),
        },
    );
    rejected(
        &mut c,
        Command::Substitute {
            id,
            values: values(&[("absent", "2")]),
        },
    );
    let mut c = core();
    let id = define(&mut c, "f", "x", false);
    edit(
        &mut c,
        Command::Assume {
            symbol: "x".into(),
            assumption: Assumption {
                domain: Domain::Positive,
                ..Default::default()
            },
        },
    );
    assert!(matches!(
        rejected(
            &mut c,
            Command::Substitute {
                id,
                values: values(&[("x", "-1/3")])
            }
        ),
        Error::Domain(_)
    ));
    rejected(
        &mut c,
        Command::Substitute {
            id,
            values: values(&[("x", "0")]),
        },
    );
    edit(
        &mut c,
        Command::Assume {
            symbol: "x".into(),
            assumption: Assumption {
                dimension: Some([0, 1, 0]),
                ..Default::default()
            },
        },
    );
    assert!(matches!(
        rejected(
            &mut c,
            Command::Substitute {
                id,
                values: values(&[("x", "2")])
            }
        ),
        Error::Unsupported(_)
    ));
}
#[test]
fn bound_dummies_are_not_replaced_and_unreduced_calculus_is_rejected_explicitly() {
    let mut c = core();
    let id = define(&mut c, "area", r"\int_{0}^{x} t^{2}\,dt", true);
    substitute(&mut c, id, &[("x", "2")]);
    assert_eq!(
        c.project().graph.value(output(&c, id)).unwrap(),
        Rational::new(8.into(), 3.into())
    );
    let derivative = define(&mut c, "d", r"\frac{d}{dx}x^{2}", true);
    assert!(matches!(
        rejected(
            &mut c,
            Command::Substitute {
                id: derivative,
                values: values(&[("x", "2")])
            }
        ),
        Error::Unsupported(_)
    ));
}
#[test]
fn natural_reference_rendering_retains_machine_identity_and_raw_source_syntax() {
    let mut c = core();
    define(&mut c, "a", "4", false);
    let id = define(&mut c, "b", "@a+3", false);
    let s = c.snapshot();
    let cell = s.cells.iter().find(|c| c.cell.id == id).unwrap();
    assert!(cell.expression.contains("@a"));
    assert!(cell.mathml.contains("data-reference=\"a\""));
    assert!(!cell.mathml.contains("<mo>@</mo>"));
    assert!(cell.definition_mathml.contains("<mo>:=</mo>"));
    assert!(cell.definition_mathml.contains("<mi>b</mi>"));
    assert!(matches!(
        &c.project().graph.nodes[cell.cell.root],
        Node::Add(..)
    ));
}
#[test]
fn explicit_model_roles_do_not_hide_self_dependent_or_implicit_equations() {
    let mut c = core();
    define(&mut c, "implicit", "x^2=y^2", true);
    define(&mut c, "self", "z=z^2", true);
    for cell in c.snapshot().cells {
        assert!(cell.dependent_symbol.is_none());
        assert_eq!(cell.parameters, cell.symbols);
    }
    let preview = c.preview_latex("z=x^2-y^2", None).unwrap();
    assert_eq!(preview.parameters, ["x", "y"]);
    assert_eq!(preview.dependent_symbol.as_deref(), Some("z"));
}
#[test]
fn substitution_request_and_recipe_shapes_remain_closed_and_bounded() {
    assert!(
        serde_json::from_str::<Command>(
            r#"{"method":"math.substitute","id":1,"values":{"x":"1/3"},"unexpected":true}"#
        )
        .is_err()
    );
    assert!(substitution::validate(&BTreeMap::new()).is_err());
    assert!(substitution::literal("sqrt(2)").is_err());
    assert!(substitution::literal(&"1".repeat(257)).is_err());
}

#[test]
fn explicit_model_numeric_evaluation_does_not_require_an_input_value_for_its_output() {
    let mut c = core();
    let id = define(&mut c, "surface", "z=x^2-y^2", true);
    let snapshot = edit(
        &mut c,
        Command::Transform {
            max_width: None,
            id,
            operation: "evaluate".into(),
            variable: "x".into(),
            bindings: BTreeMap::from([("x".into(), 2.), ("y".into(), 3.)]),
        },
    );
    let cell = &snapshot.cells[0];
    assert_eq!(cell.cell.output.as_ref().unwrap().trust, Trust::Approximate);
    assert!(cell.result_mathml.as_ref().unwrap().contains("<mo>≈</mo>"));
    assert!(cell.result_mathml.as_ref().unwrap().contains("<mi>z</mi>"));
    let Node::Equation(_, right) = c.project().graph.nodes[output(&c, id)] else {
        panic!("output equation lost")
    };
    assert_eq!(
        c.project().graph.value(right).unwrap(),
        Rational::from_integer((-5).into())
    );
}

#[test]
fn research_branch_applies_assumptions_and_definition_as_one_revision() {
    let mut c = core();
    define(&mut c, "original", "sqrt(x^2)", false);
    let baseline = c.snapshot();
    let request = |source: &str| Request {
        expected_revision: baseline.revision,
        actor: Actor::Ai,
        command: Command::BranchResearch {
            branch: "research-1".into(),
            solve_for: None,
            name: "research1".into(),
            source: source.into(),
            source_format: SourceFormat::Latex,
            assumptions: BTreeMap::from([(
                "x".into(),
                Assumption {
                    domain: Domain::Real,
                    nonzero: false,
                    dimension: None,
                },
            )]),
        },
    };
    assert!(c.apply(request(r"\frac{")).is_err());
    assert_eq!(c.snapshot().revision, baseline.revision);
    assert_eq!(c.snapshot().branches, baseline.branches);

    let result = c.apply(request(r"\sqrt{x^2}")).unwrap();
    assert_eq!(result.revision, baseline.revision + 1);
    assert_eq!(result.active, "research-1");
    assert_eq!(result.cells.len(), 2);
    assert_eq!(result.cells[0].result_text.as_deref(), Some("abs(x)"));
    assert_eq!(result.cells[1].result_text.as_deref(), Some("abs(x)"));
    assert_eq!(
        result.history.first().unwrap().command["method"],
        "math.branch_research"
    );

    let base = edit(
        &mut c,
        Command::Checkout {
            name: baseline.active.clone(),
        },
    );
    assert_eq!(base.assumptions, baseline.assumptions);
    assert_eq!(base.cells.len(), 1);
    assert_eq!(base.cells[0].result_text, baseline.cells[0].result_text);
    edit(&mut c, Command::Undo);
    let undone = edit(&mut c, Command::Undo);
    assert_eq!(undone.branches, baseline.branches);
    assert_eq!(undone.active, baseline.active);
}

#[test]
fn approved_intersection_replays_after_reopening_and_changing_the_domain() {
    let mut c = core();
    let proposal = |source: &str| Command::BranchResearch {
        branch: "intersections".into(),
        name: "crossing".into(),
        source: source.into(),
        source_format: SourceFormat::Latex,
        assumptions: BTreeMap::from([(
            "x".into(),
            Assumption {
                domain: Domain::Negative,
                ..Default::default()
            },
        )]),
        solve_for: Some("x".into()),
    };
    // An equation outside the solver's scope cannot leave a half-created branch.
    rejected(&mut c, proposal("x^3=2"));
    let snapshot = edit(&mut c, proposal("x^2=-x"));
    assert_eq!(snapshot.revision, 1);
    let id = snapshot.selected.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("intersections.symbio");
    ProjectStore::open(&path)
        .unwrap()
        .save(c.project())
        .unwrap();
    let mut reopened = AppCore::new(ProjectStore::read_snapshot(&path).unwrap()).unwrap();
    let check = |c: &AppCore, expected: &[&str]| {
        let graph = &c.project().graph;
        let Node::Solutions { values, variable } = &graph.nodes[output(c, id)] else {
            panic!("expected roots");
        };
        assert_eq!(variable, "x");
        assert_eq!(
            values
                .iter()
                .map(|&root| graph.text(root))
                .collect::<Vec<_>>(),
            expected
        );
    };
    edit(&mut reopened, Command::Recalculate { id: Some(id) });
    check(&reopened, &["-1"]);
    edit(
        &mut reopened,
        Command::Assume {
            symbol: "x".into(),
            assumption: Assumption {
                domain: Domain::Nonpositive,
                ..Default::default()
            },
        },
    );
    check(&reopened, &["-1", "0"]);
    assert!(reopened.project().branches["main"].cells.is_empty());
}

#[test]
fn root_counts_replay_on_interval_edits_even_for_constant_equations() {
    let mut c = core();
    let id = define(&mut c, "f", "(x-1)^4*x^2*(x+2)=0", false);
    let transform = |id| Command::Transform {
        max_width: None,
        id,
        operation: "count_real_roots".into(),
        variable: "x".into(),
        bindings: BTreeMap::new(),
    };
    let assume = |interval: &str, nonzero| Command::Assume {
        symbol: "x".into(),
        assumption: Assumption {
            domain: Domain::Interval(interval.parse().unwrap()),
            nonzero,
            ..Default::default()
        },
    };
    assert_eq!(
        edit(&mut c, transform(id)).cells[0].result_text.as_deref(),
        Some("3")
    );
    for (domain, excluded_zero, expected) in [
        ("[-2, 1]", false, "3"),
        ("(-2, 1)", false, "1"),
        ("(-2, 1)", true, "0"),
        ("(-inf, 1]", true, "2"),
        ("[1, inf)", false, "1"),
        ("[0,0]", true, "0"),
    ] {
        let result = edit(&mut c, assume(domain, excluded_zero));
        assert_eq!(result.cells[0].result_text.as_deref(), Some(expected));
        assert_eq!(
            result.cells[0].cell.output.as_ref().unwrap().precision,
            "exact"
        );
    }
    let identity = define(&mut c, "same", "1=1", false);
    assert_eq!(
        edit(&mut c, transform(identity)).cells[1]
            .result_text
            .as_deref(),
        Some("0")
    );
    let singleton = edit(&mut c, assume("[0,0]", false));
    assert_eq!(singleton.cells[1].result_text.as_deref(), Some("1"));
    let unbounded = edit(&mut c, assume("(0,inf)", false));
    assert!(unbounded.cells[1].cell.output.is_none());
    assert!(unbounded.cells[1].cell.calculation_error.is_some());
    let singular = define(&mut c, "singular", "x/x=1", false);
    assert!(matches!(
        rejected(&mut c, transform(singular)),
        Error::Unsupported(_)
    ));
}

#[test]
fn isolating_intervals_are_exact_disjoint_and_replayable() {
    let mut c = core();
    let id = define(&mut c, "f", "x^3-3*x+1=0", false);
    let run = |id| Command::Transform {
        max_width: None,
        id,
        operation: "isolate_real_roots".into(),
        variable: "x".into(),
        bindings: BTreeMap::new(),
    };
    let assume = |domain, nonzero| Command::Assume {
        symbol: "x".into(),
        assumption: Assumption {
            domain,
            nonzero,
            ..Default::default()
        },
    };
    let expected = "(-2, -1) ∪ (0, 1) ∪ (1, 2)";
    let result = edit(&mut c, run(id));
    assert_eq!(result.cells[0].result_text.as_deref(), Some(expected));
    assert!(
        result.cells[0]
            .result_mathml
            .as_ref()
            .unwrap()
            .contains("<mo>∪</mo>")
    );
    assert_eq!(
        result.cells[0].cell.output.as_ref().unwrap().precision,
        "exact"
    );

    edit(&mut c, Command::Compact {});
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("roots.symbio");
    ProjectStore::open(&path)
        .unwrap()
        .save(c.project())
        .unwrap();
    let mut c = AppCore::new(ProjectStore::read_snapshot(&path).unwrap()).unwrap();
    assert_eq!(c.snapshot().cells[0].result_text.as_deref(), Some(expected));
    assert_eq!(
        edit(&mut c, Command::Recalculate { id: Some(id) }).cells[0]
            .result_text
            .as_deref(),
        Some(expected)
    );
    edit(
        &mut c,
        assume(Domain::Interval("[-2,1]".parse().unwrap()), false),
    );
    let r = edit(
        &mut c,
        Command::Define {
            id: Some(id),
            name: "f".into(),
            source: "(x+2)^4*x^2*(x-1)=0".into(),
        },
    );
    assert_eq!(r.cells[0].result_text.as_deref(), Some("{-2} ∪ {0} ∪ {1}"));
    for (interval, nonzero, result) in [
        ("(-2,1]", true, "{1}"),
        ("(-2,1)", false, "{0}"),
        ("(-2,1)", true, "∅"),
        ("[0,0]", true, "∅"),
        ("[1,inf)", false, "{1}"),
        ("[9,10]", false, "∅"),
    ] {
        assert_eq!(
            edit(
                &mut c,
                assume(Domain::Interval(interval.parse().unwrap()), nonzero)
            )
            .cells[0]
                .result_text
                .as_deref(),
            Some(result)
        );
    }
    let same = define(&mut c, "same", "1=1", false);
    assert!(matches!(rejected(&mut c, run(same)), Error::Unsupported(_)));
    edit(
        &mut c,
        assume(Domain::Interval("[1/3,1/3]".parse().unwrap()), false),
    );
    assert_eq!(
        edit(&mut c, run(same)).cells[1].result_text.as_deref(),
        Some("{1/3}")
    );
    assert_eq!(
        edit(
            &mut c,
            assume(Domain::Interval("[0,0]".parse().unwrap()), true)
        )
        .cells[1]
            .result_text
            .as_deref(),
        Some("∅")
    );
    let no_identity = edit(&mut c, assume(Domain::Complex, false));
    assert!(
        no_identity
            .cells
            .iter()
            .all(|c| c.cell.calculation_error.is_some() && c.cell.output.is_none())
    );
}

#[test]
fn isolation_separates_close_repeated_rational_roots_without_rounding() {
    let mut c = core();
    let id = define(&mut c, "close", "(10000*t-1)^2*(10000*t-2)=0", false);
    edit(
        &mut c,
        Command::Transform {
            max_width: None,
            id,
            operation: "isolate_real_roots".into(),
            variable: "t".into(),
            bindings: BTreeMap::new(),
        },
    );
    let graph = &c.project().graph;
    let Node::RootIntervals(pairs) = &graph.nodes[output(&c, id)] else {
        panic!("expected isolating intervals")
    };
    assert_eq!(pairs.len(), 2);
    for (pair, known) in pairs.iter().zip(["1/10000", "1/5000"]) {
        let [lo, hi] = pair.map(|id| graph.value(id).unwrap());
        let root = graph::rational(known).unwrap();
        assert!(lo < root && root < hi || lo == root && root == hi);
    }
    assert!(graph.value(pairs[0][1]).unwrap() <= graph.value(pairs[1][0]).unwrap());
}

#[test]
fn requested_width_survives_save_recalculation_and_reproduction() {
    // A full assumption table must still leave room for the method and width in the evidence.
    let mut project = Project::empty("Refined roots").unwrap();
    for i in 0..63 {
        project
            .current_mut()
            .assumptions
            .insert(format!("a{i}"), Assumption::default());
    }
    project
        .current_mut()
        .assumptions
        .insert("x".into(), Assumption::default());
    let mut c = AppCore::new(project).unwrap();
    let id = define(&mut c, "roots", "x*(x^2-2)^2=0", false);
    let run = |width: &str| Command::Transform {
        id,
        variable: "x".into(),
        operation: "isolate_real_roots".into(),
        max_width: Some(width.into()),
        bindings: BTreeMap::new(),
    };
    let coarse = edit(&mut c, run("1/10")).cells[0].result_text.clone();
    let fine = edit(&mut c, run("0.001")).cells[0].result_text.clone();
    assert_ne!(coarse, fine);
    assert_eq!(edit(&mut c, run("1/1000")).cells[0].result_text, fine);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("refined.symbio");
    ProjectStore::open(&path)
        .unwrap()
        .save(c.project())
        .unwrap();
    let mut c = AppCore::new(ProjectStore::read_snapshot(&path).unwrap()).unwrap();
    assert_eq!(
        edit(&mut c, Command::Recalculate { id: Some(id) }).cells[0].result_text,
        fine
    );
    let domain = Domain::Interval("[0, 2]".parse().unwrap());
    let result = edit(
        &mut c,
        Command::Assume {
            symbol: "x".into(),
            assumption: Assumption {
                domain,
                nonzero: true,
                ..Default::default()
            },
        },
    );
    let cell = &result.cells[0].cell;
    assert_eq!(
        cell.calculation.as_ref().unwrap().max_width.as_deref(),
        Some("1/1000")
    );
    let g = &c.project().graph;
    let Node::RootIntervals(pairs) = &g.nodes[output(&c, id)] else {
        panic!("expected intervals")
    };
    let [[a, b]] = pairs.as_slice() else {
        panic!("expected only the positive repeated root")
    };
    let (a, b) = (g.value(*a).unwrap(), g.value(*b).unwrap());
    let two = graph::rational("2").unwrap();
    assert!(&a * &a < two && &b * &b > two);
    assert!(b - a <= graph::rational("1/1000").unwrap());
    let package = reproduction::capture(c.project()).unwrap();
    let reloaded = reproduction::from_bytes(&reproduction::to_bytes(&package).unwrap()).unwrap();
    assert!(reproduction::verify(&reloaded).unwrap().reproduced);
    for width in ["", "no", "-1", "0", "0.000", "1/0", "1/2/3"] {
        assert!(matches!(
            rejected(&mut c, run(width)),
            Error::InvalidRootWidth
        ));
    }
    let invalid_operation = Command::Transform {
        id,
        operation: "count_real_roots".into(),
        variable: "x".into(),
        max_width: Some("1/10".into()),
        bindings: BTreeMap::new(),
    };
    assert!(matches!(
        rejected(&mut c, invalid_operation),
        Error::InvalidRootWidth
    ));
}

#[test]
fn isolation_budget_applies_to_all_refined_intervals_atomically() {
    let mut c = core();
    let quartic = "x^4-5*x^2+5=0";
    let id = define(&mut c, "f", quartic, false);
    let refine = || Command::Transform {
        id,
        variable: "x".into(),
        operation: "isolate_real_roots".into(),
        max_width: Some(format!("0.{}1", "0".repeat(100))),
        bindings: BTreeMap::new(),
    };
    assert!(matches!(
        rejected(&mut c, refine()),
        Error::RootIsolationLimit
    ));
    let change = |source: &str| Command::Define {
        id: Some(id),
        name: "f".into(),
        source: source.into(),
    };
    edit(&mut c, change("x=0"));
    edit(&mut c, refine());
    let changed = edit(&mut c, change(quartic));
    assert_eq!(changed.cells[0].cell.source, quartic);
    assert_eq!(
        changed.cells[0].cell.calculation_error.as_deref(),
        Some("root_isolation_limit")
    );
    assert!(changed.cells[0].cell.output.is_none());
    let recovered = edit(
        &mut c,
        Command::Assume {
            symbol: "x".into(),
            assumption: Assumption {
                domain: Domain::Interval("[0,1]".parse().unwrap()),
                ..Default::default()
            },
        },
    );
    assert_eq!(recovered.cells[0].result_text.as_deref(), Some("∅"));
    assert!(recovered.cells[0].cell.calculation_error.is_none());
}
