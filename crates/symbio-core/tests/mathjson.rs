use serde_json::{Value, json};
use symbio_core::{mathjson::*, *};
fn load(value: Value) -> AppCore {
    import(&serde_json::to_vec(&value).unwrap()).unwrap()
}
fn edit(c: &mut AppCore, command: Command) {
    c.apply(Request {
        expected_revision: c.project().revision,
        actor: Actor::Human,
        command,
    })
    .unwrap();
}
fn envelope(expression: Value) -> Value {
    json!({"format":"symbio.mathjson","version":1,"name":"f","expression":expression,"assumptions":{}})
}
#[test]
fn integers_and_rationals_remain_exact_beyond_float64() {
    let c = load(json!(["Add",{"num":"9007199254740993"},["Rational",{"num":"1"},{"num":"3"}]]));
    let cell = &c.project().current().cells[0];
    assert_eq!(
        c.project()
            .graph
            .value(cell.output.as_ref().unwrap().root.unwrap())
            .unwrap(),
        graph::rational("27021597764222980/3").unwrap()
    );
    let e = export(c.project(), cell.id).unwrap();
    let restored = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(
        c.snapshot().cells[0].result_text,
        restored.snapshot().cells[0].result_text
    );
    let neg = load(json!(["Rational", -3, 4]));
    assert_eq!(neg.snapshot().cells[0].result_text.as_deref(), Some("-3/4"));
}
#[test]
fn assumptions_are_preserved_in_context_and_never_inferred_for_bare_input() {
    let expression = json!(["Sqrt", ["Power", "x", 2]]);
    let bare = load(expression.clone());
    assert!(bare.project().current().assumptions.is_empty());
    assert_ne!(
        bare.snapshot().cells[0].result_text.as_deref(),
        Some("abs(x)")
    );
    let mut v = envelope(expression);
    v["assumptions"] = json!({"x":{"domain":"real","nonzero":false,"dimension":null}});
    let real = load(v);
    assert_eq!(
        real.snapshot().cells[0].result_text.as_deref(),
        Some("abs(x)")
    );
    let e = export(real.project(), 1).unwrap();
    assert_eq!(e.assumptions["x"].domain, Domain::Real);
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(
        copy.project().current().assumptions,
        real.project().current().assumptions
    );
}
#[test]
fn references_export_as_standalone_definitions_without_changing_owner() {
    let mut c = AppCore::new(Project::empty("Original").unwrap()).unwrap();
    for (name, source) in [("a", "4"), ("b", "@a+x")] {
        edit(
            &mut c,
            Command::Define {
                id: None,
                name: name.into(),
                source: source.into(),
            },
        );
    }
    let before = serde_json::to_value(c.snapshot()).unwrap();
    let e = export(c.project(), 2).unwrap();
    assert!(!e.expression.to_string().contains('@'));
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(copy.project().current().cells.len(), 1);
    assert!(copy.snapshot().dependencies.is_empty());
    assert_eq!(
        copy.snapshot().cells[0].result_text,
        c.snapshot().cells[1].result_text
    );
    assert_eq!(before, serde_json::to_value(c.snapshot()).unwrap());
}
#[test]
fn nested_lists_are_matrices_and_multiply_uses_matrix_product() {
    let a = json!(["List", ["List", 1, 2], ["List", 3, 4]]);
    let c = load(json!(["Multiply", a.clone(), a]));
    let s = c.snapshot();
    assert_eq!(s.cells[0].kind, "matrix");
    assert!(s.cells[0].result_text.as_ref().unwrap().contains("22"));
    let e = export(c.project(), 1).unwrap();
    let mut copy = import(&to_bytes(&e).unwrap()).unwrap();
    edit(
        &mut copy,
        Command::Transform {
            max_width: None,
            id: 1,
            operation: "determinant".into(),
            variable: "x".into(),
            bindings: Default::default(),
        },
    );
    assert_eq!(copy.snapshot().cells[0].result_text.as_deref(), Some("4"));
}
#[test]
fn explicit_equations_can_be_solved_after_import() {
    let mut c = load(json!(["Equal", ["Power", "x", 2], 4]));
    assert_eq!(c.snapshot().cells[0].kind, "equation");
    edit(
        &mut c,
        Command::Transform {
            max_width: None,
            id: 1,
            operation: "solve".into(),
            variable: "x".into(),
            bindings: Default::default(),
        },
    );
    let result = c.snapshot().cells[0].result_text.clone().unwrap();
    assert!(result.contains("-2"));
    assert!(result.contains('2'));
}
#[test]
fn objects_functions_symbols_negation_and_constants_have_explicit_meanings() {
    for v in [
        json!({"fn":["Add",{"sym":"alpha"},{"num":"2"}]}),
        json!(["Negate", "x"]),
        json!(["Ln", "x"]),
        json!(["Sin", "x"]),
        json!(["Exp", "x"]),
        json!("Pi"),
        json!("ExponentialE"),
        json!("e"),
    ] {
        let c = load(v);
        assert!(c.snapshot().cells[0].cell.output.is_some());
    }
    assert_eq!(load(json!("e")).snapshot().cells[0].parameters, vec!["e"]);
    for head in [
        "Log",
        "Integrate",
        "Derivative",
        "Apply",
        "Run",
        "HadamardProduct",
        "Unknown",
    ] {
        assert!(
            import(&serde_json::to_vec(&json!([head, "x"])).unwrap()).is_err(),
            "{head}"
        );
    }
}
#[test]
fn unsupported_or_ambiguous_numbers_metadata_shapes_and_contexts_fail() {
    for v in [
        json!({"num":"0.1","precision":0}),
        json!({"num":"0.1","precision":null}),
        json!({"num":"1e","precision":3}),
        json!("Infinity"),
        json!("NaN"),
        json!("GoldenRatio"),
        json!({"sym":2}),
        json!({"sym":"123"}),
        json!({"sym":"x","latex":"x"}),
        json!(["Rational", 1, 0]),
        json!(["List", 1, 2]),
        json!(["List", ["List", 1], ["List", 2, 3]]),
        json!(["Add", 1]),
        json!({"str":"x"}),
        json!("半径"),
    ] {
        assert!(import(&serde_json::to_vec(&v).unwrap()).is_err(), "{v}");
    }
    let mut v = envelope(json!(1));
    v["version"] = 2.into();
    assert!(import(&serde_json::to_vec(&v).unwrap()).is_err());
    v["version"] = 1.into();
    v["extra"] = true.into();
    assert!(import(&serde_json::to_vec(&v).unwrap()).is_err());
}
#[test]
fn bounds_and_no_clobber_are_enforced() {
    assert!(import(&vec![b' '; MAX_BYTES + 1]).is_err());
    let mut v = json!("x");
    for _ in 0..50 {
        v = json!(["Sqrt", v]);
    }
    assert!(import(&serde_json::to_vec(&v).unwrap()).is_err());
    let c = load(json!(["Add", "x", 1]));
    let e = export(c.project(), 1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.json");
    write_new(&path, &e).unwrap();
    let before = read(&path).unwrap();
    assert!(write_new(&path, &e).is_err());
    assert_eq!(before, read(&path).unwrap());
}
#[test]
fn calculus_exports_authored_binder_instead_of_its_cached_result() {
    let mut c = AppCore::new(Project::empty("Calculus").unwrap()).unwrap();
    edit(
        &mut c,
        Command::DefineLatex {
            id: None,
            name: "f".into(),
            source: r"\int_0^1 x^2\,dx".into(),
        },
    );
    let e = export(c.project(), 1).unwrap();
    assert_eq!(
        e.expression,
        json!(["Integrate", ["Power", "x", {"num":"2"}], ["Tuple", "x", {"num":"0"}, {"num":"1"}]])
    );
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(copy.snapshot().cells[0].result_text.as_deref(), Some("1/3"));
    let c = load(json!(["Divide", 1, 0]));
    assert_eq!(
        c.snapshot().cells[0].cell.calculation_error.as_deref(),
        Some("domain_error")
    );
}

#[test]
fn calculus_forms_preserve_binders_and_compute_exactly() {
    for (v, expected) in [
        (json!(["D", ["Power", "x", 3], "x"]), "(3 * (x ^ 2))"),
        (
            json!(["Integrate", ["Power", "x", 2], ["Tuple", "x", 0, 2]]),
            "8/3",
        ),
        (
            json!(["Sum", ["Power", "k", 2], ["Tuple", "k", 1, 3]]),
            "14",
        ),
        (json!(["Product", "k", ["Tuple", "k", 1, 4]]), "24"),
        (json!(["Sum", "k", ["Tuple", "k", 3, 1]]), "0"),
        (json!(["Product", "k", ["Tuple", "k", 3, 1]]), "1"),
    ] {
        let c = load(v);
        assert_eq!(c.snapshot().cells[0].result_text.as_deref(), Some(expected));
        let e = export(c.project(), 1).unwrap();
        let copy = import(&to_bytes(&e).unwrap()).unwrap();
        assert_eq!(
            copy.snapshot().cells[0].result_text,
            c.snapshot().cells[0].result_text
        );
        assert_eq!(export(copy.project(), 1).unwrap().expression, e.expression);
    }
}
#[test]
fn calculus_structure_scope_and_context_survive_roundtrip() {
    let v = json!([
        "Sum",
        ["Integrate", ["Add", "x", "k"], ["Tuple", "x", 0, "y"]],
        ["Tuple", "k", 1, 3]
    ]);
    let c = load(v);
    let s = c.snapshot();
    assert_eq!(s.cells[0].parameters, vec!["y"]);
    let e = export(c.project(), 1).unwrap();
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(export(copy.project(), 1).unwrap().expression, e.expression);
    // An unsupported evaluation must retain its authored mathematical object.
    let c = load(json!(["Integrate", ["Sin", ["Power", "x", 2]], "x"]));
    assert_eq!(
        c.snapshot().cells[0].cell.calculation_error.as_deref(),
        Some("unsupported")
    );
    assert!(
        export(c.project(), 1)
            .unwrap()
            .expression
            .to_string()
            .contains("Integrate")
    );
    // Bare D remains a physical symbol, while [D, body, variable] is an operator.
    assert_eq!(load(json!("D")).snapshot().cells[0].parameters, vec!["D"]);
    let c = load(json!(["D", ["D", ["Power", "x", 3], "x"], "x"]));
    assert!(c.snapshot().cells[0].cell.source.contains("\\frac"));
}
#[test]
fn ambiguous_calculus_and_invalid_shapes_are_rejected() {
    for v in [
        json!(["D", "x"]),
        json!(["D", "x", 2]),
        json!(["D", "x", "Pi"]),
        json!(["Derivative", "x", "x"]),
        json!(["Integrate", "x", ["Tuple", 0, 1]]),
        json!(["Integrate", "x", ["Tuple", "x", 0]]),
        json!(["Integrate", "x", "x", "y"]),
        json!(["Sum", "k", ["Tuple", "k", 1, 3, 2]]),
        json!(["Sum", "k", "k"]),
        json!(["Integrate", "x", ["Tuple", "x", 0, "Infinity"]]),
        json!(["D", ["List", ["List", 1]], "x"]),
        json!(["Product", "x", ["Tuple", "x", ["Equal", "a", "b"], 3]]),
    ] {
        assert!(import(&serde_json::to_vec(&v).unwrap()).is_err(), "{v}");
    }
    assert!(matches!(
        import(&serde_json::to_vec(&json!(["Sum", "k", ["Tuple", "k", 1, 300]])).unwrap()),
        Err(Error::Limit)
    ));
    let c = load(json!(["Sum", "k", ["Tuple", "k", ["Rational", 1, 2], 3]]));
    assert_eq!(
        c.snapshot().cells[0].cell.calculation_error.as_deref(),
        Some("unsupported")
    );
}

#[test]
fn calculus_variable_objects_and_bounds_keep_free_parameters() {
    for v in [
        json!({"fn":["Integrate", {"fn":["Power", "x", 2]}, {"sym":"x"}]}),
        json!(["D", ["Power", "theta", 3], {"sym":"theta"}]),
        json!(["Sum", "k", {"fn":["Tuple", {"sym":"k"}, "k", 3]}]),
        json!([
            "Sum",
            ["Sum", "k", ["Tuple", "k", 1, 2]],
            ["Tuple", "k", 1, 3]
        ]),
    ] {
        let c = load(v);
        let e = export(c.project(), 1).unwrap();
        let copy = import(&to_bytes(&e).unwrap()).unwrap();
        assert_eq!(e.expression, export(copy.project(), 1).unwrap().expression);
        assert_eq!(
            c.snapshot().cells[0].parameters,
            copy.snapshot().cells[0].parameters
        );
    }
    let c = load(json!(["Sum", "k", ["Tuple", "k", "k", 3]]));
    assert_eq!(c.snapshot().cells[0].parameters, vec!["k"]);
    let mut v = envelope(json!(["Integrate", ["Power", "x", 2], "x"]));
    v["assumptions"] = json!({"x":{"domain":"positive","nonzero":true,"dimension":null}});
    let c = load(v);
    let e = export(c.project(), 1).unwrap();
    assert_eq!(e.assumptions["x"].domain, Domain::Positive);
    assert!(
        c.snapshot().cells[0]
            .cell
            .output
            .as_ref()
            .unwrap()
            .conditions
            .iter()
            .any(|s| s.contains("constant C"))
    );
}

#[test]
fn binder_operands_do_not_capture_surrounding_operations_in_generated_latex() {
    for v in [
        json!(["Add", ["D", ["Power", "x", 2], "x"], "x"]),
        json!(["Multiply", ["D", ["Power", "x", 2], "x"], "x"]),
        json!(["Power", ["D", ["Power", "x", 2], "x"], 2]),
        json!(["Multiply", ["Sum", "k", ["Tuple", "k", 1, 3]], "k"]),
        json!(["Power", ["Product", "k", ["Tuple", "k", 1, 3]], 2]),
        json!(["Multiply", ["Integrate", ["Power", "x", 2], "x"], "x"]),
        json!([
            "Add",
            ["Integrate", ["Power", "x", 2], ["Tuple", "x", 0, 2]],
            "x"
        ]),
    ] {
        let mut g = graph::Graph::default();
        let root = decode(&mut g, &v).unwrap();
        let expected = encode(&g, root).unwrap();
        let c = load(v.clone());
        assert_eq!(export(c.project(), 1).unwrap().expression, expected, "{v}");
    }
    let c = load(json!(["Add", ["D", ["Power", "x", 2], "x"], "x"]));
    assert_eq!(
        c.snapshot().cells[0].result_text.as_deref(),
        Some("(3 * x)")
    );
}

#[test]
fn determinant_and_transpose_preserve_authored_matrix_operations() {
    let m = json!(["List", ["List", 1, 2], ["List", 3, 4]]);
    for v in [
        json!(["Determinant", m]),
        json!(["Transpose", m]),
        json!(["Determinant", ["Transpose", m]]),
        json!(["Transpose", ["Transpose", m]]),
        json!(["Transpose", ["List", ["List", 1, 2, 3], ["List", 4, 5, 6]]]),
    ] {
        let c = load(v);
        let e = export(c.project(), 1).unwrap();
        let copy = import(&to_bytes(&e).unwrap()).unwrap();
        assert_eq!(e.expression, export(copy.project(), 1).unwrap().expression);
        assert_eq!(
            c.snapshot().cells[0].result_text,
            copy.snapshot().cells[0].result_text
        );
        assert!(copy.snapshot().cells[0].cell.output.is_some());
    }
    assert_eq!(
        load(json!(["Determinant", m])).snapshot().cells[0]
            .result_text
            .as_deref(),
        Some("-2")
    );
    assert_eq!(
        load(json!([
            "Determinant",
            ["List", ["List", 1, 2], ["List", 2, 4]]
        ]))
        .snapshot()
        .cells[0]
            .result_text
            .as_deref(),
        Some("0")
    );
    for v in [
        json!(["Determinant", 5]),
        json!(["Transpose", "x"]),
        json!(["Determinant", ["List", ["List", 1, 2, 3]]]),
        json!(["Transpose", m, 1, 2]),
        json!(["Determinant", m, 0]),
        json!(["ConjugateTranspose", m]),
    ] {
        assert!(import(&serde_json::to_vec(&v).unwrap()).is_err(), "{v}");
    }
}

#[test]
fn matrix_exchange_results_have_independently_checked_entries_and_rationals() {
    let c = load(json!([
        "Transpose",
        ["List", ["List", 1, 2, 3], ["List", 4, 5, 6]]
    ]));
    let root = c.project().current().cells[0]
        .output
        .as_ref()
        .unwrap()
        .root
        .unwrap();
    let graph::Node::Matrix {
        rows,
        cols,
        entries,
    } = &c.project().graph.nodes[root]
    else {
        panic!("matrix result required")
    };
    assert_eq!((*rows, *cols), (3, 2));
    let values: Vec<_> = entries
        .iter()
        .map(|&id| graph::rat_text(&c.project().graph.value(id).unwrap()))
        .collect();
    assert_eq!(values, ["1", "4", "2", "5", "3", "6"]);
    let c = load(json!([
        "Determinant",
        [
            "List",
            ["List", ["Rational", 1, 2], ["Rational", 1, 3]],
            ["List", ["Rational", 2, 3], ["Rational", 3, 4]]
        ]
    ]));
    assert_eq!(c.snapshot().cells[0].result_text.as_deref(), Some("11/72"));
}

#[test]
fn explicit_matrix_product_keeps_order_shape_and_authored_operation() {
    let a = json!(["List", ["List", 1, 2], ["List", 3, 4]]);
    let b = json!(["List", ["List", 5, 6], ["List", 7, 8]]);
    let c = load(json!(["MatrixMultiply", a, b]));
    assert_eq!(
        c.snapshot().cells[0].result_text.as_deref(),
        Some("matrix(2x2; 19, 22, 43, 50)")
    );
    let e = export(c.project(), 1).unwrap();
    assert_eq!(e.expression[0], "MatrixMultiply");
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(
        c.snapshot().cells[0].result_text,
        copy.snapshot().cells[0].result_text
    );
    assert_ne!(
        c.snapshot().cells[0].result_text,
        load(json!(["MatrixMultiply", b, a])).snapshot().cells[0].result_text
    );
    for v in [
        json!(["MatrixMultiply", 2, a]),
        json!(["MatrixMultiply", a]),
        json!(["MatrixMultiply", a, b, a]),
        json!(["MatrixMultiply", a, ["List", ["List", 1, 2, 3]]]),
        json!(["HadamardProduct", a, b]),
    ] {
        assert!(import(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}

#[test]
fn inverse_matrix_exchange_keeps_exact_values_and_domain_failures() {
    let m = json!(["List", ["List", 1, 2], ["List", 3, 4]]);
    let c = load(json!(["Inverse", m]));
    assert_eq!(
        c.snapshot().cells[0].result_text.as_deref(),
        Some("matrix(2x2; -2, 1, 3/2, -1/2)")
    );
    let e = export(c.project(), 1).unwrap();
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(
        copy.snapshot().cells[0].result_text,
        c.snapshot().cells[0].result_text
    );
    let singular = load(json!(["Inverse", ["List", ["List", 1, 2], ["List", 2, 4]]]));
    assert_eq!(
        singular.snapshot().cells[0]
            .cell
            .calculation_error
            .as_deref(),
        Some("domain_error")
    );
    let e = export(singular.project(), 1).unwrap();
    let copy = import(&to_bytes(&e).unwrap()).unwrap();
    assert_eq!(
        copy.snapshot().cells[0].cell.calculation_error.as_deref(),
        Some("domain_error")
    );
    for v in [
        json!(["Inverse", 2]),
        json!(["Inverse", "x"]),
        json!(["Inverse", ["List", ["List", 1, 2]]]),
        json!(["Inverse", m, 2]),
    ] {
        assert!(import(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}

#[test]
fn polynomial_exponential_integrals_compute_exact_definite_values() {
    let body = json!(["Multiply", "x", ["Exp", "x"]]);
    for (lower, upper, expected) in [(0, 1, "1"), (1, 0, "-1"), (1, 1, "0")] {
        let c = load(json!(["Integrate", body, ["Tuple", "x", lower, upper]]));
        assert_eq!(c.snapshot().cells[0].result_text.as_deref(), Some(expected));
        let exchange = export(c.project(), 1).unwrap();
        let copy = import(&to_bytes(&exchange).unwrap()).unwrap();
        assert_eq!(
            c.snapshot().cells[0].result_text,
            copy.snapshot().cells[0].result_text
        );
    }
    let c = load(json!([
        "Integrate",
        ["Multiply", ["Power", "x", 2], ["Exp", ["Power", "x", 2]]],
        "x"
    ]));
    assert_eq!(
        c.snapshot().cells[0].cell.calculation_error.as_deref(),
        Some("unsupported")
    );
}

#[test]
fn decimal_literals_and_declared_precision_survive_project_storage() {
    let input = br#"["Add", 1, ["Rational", 1, 8], 1.2300, {"num":"3.141592653589793238462643","precision":24}, "2.00e-30", {"num":"2","precision":1}]"#;
    let core = import(input).unwrap();
    let project = core.project();
    let literals: Vec<_> = project
        .graph
        .nodes
        .iter()
        .filter_map(|node| match node {
            graph::Node::Approximate { decimal, precision } => Some((decimal.as_str(), *precision)),
            _ => None,
        })
        .collect();
    assert_eq!(
        literals,
        [
            ("1.2300", None),
            ("3.141592653589793238462643", Some(24)),
            ("2.00e-30", None),
            ("2", Some(1))
        ]
    );
    assert!(
        project
            .graph
            .nodes
            .iter()
            .any(|node| matches!(node, graph::Node::Div(a, b) if project.graph.text(*a) == "1" && project.graph.text(*b) == "8"))
    );
    assert_eq!(
        core.snapshot().cells[0].cell.output.as_ref().unwrap().trust,
        Trust::Approximate
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("approx.symbio");
    symbio_core::ProjectStore::open(&path)
        .unwrap()
        .save(project)
        .unwrap();
    let reloaded = symbio_core::ProjectStore::open(&path)
        .unwrap()
        .load()
        .unwrap()
        .unwrap();
    let output = export(&reloaded, 1).unwrap();
    assert_eq!(output.expression, export(project, 1).unwrap().expression);
    let serialized = to_bytes(&output).unwrap();
    let imported = import(&serialized).unwrap();
    assert_eq!(
        export(imported.project(), 1).unwrap().expression,
        output.expression
    );
}

#[test]
fn reciprocal_affine_power_integrals_preserve_results_and_reject_poles() {
    let base = json!(["Add", ["Multiply", -2, "x"], 3]);
    for (body, lower, upper, expected) in [
        (json!(["Divide", 3, ["Power", base, 2]]), 0, 1, "1"),
        (json!(["Power", base, -2]), 1, 0, "-1/3"),
        (json!(["Power", base, -3]), 2, 3, "-2/9"),
        (json!(["Power", base, -2]), 1, 1, "0"),
    ] {
        let original = load(json!(["Integrate", body, ["Tuple", "x", lower, upper]]));
        let exchange = export(original.project(), 1).unwrap();
        let openmath = symbio_core::openmath::export(original.project(), 1).unwrap();
        for core in [
            original,
            import(&to_bytes(&exchange).unwrap()).unwrap(),
            symbio_core::openmath::import(&openmath).unwrap(),
        ] {
            let snapshot = core.snapshot();
            assert_eq!(snapshot.cells[0].result_text.as_deref(), Some(expected));
            assert_eq!(
                export(core.project(), 1).unwrap().expression,
                exchange.expression
            );
        }
    }
    for (lower, upper, error) in [
        (json!(-1), json!(1), "domain_error"),
        (json!(1), json!(-1), "domain_error"),
        (json!(0), json!(1), "domain_error"),
        (json!(0), json!(0), "domain_error"),
        (json!(1), json!("y"), "unsupported"),
    ] {
        let c = load(json!([
            "Integrate",
            ["Divide", 1, ["Power", "x", 2]],
            ["Tuple", "x", lower, upper]
        ]));
        let snapshot = c.snapshot();
        assert!(snapshot.cells[0].cell.output.is_none());
        assert_eq!(
            snapshot.cells[0].cell.calculation_error.as_deref(),
            Some(error)
        );
    }
}

#[test]
fn reciprocal_affine_integrals_return_exact_real_logarithms() {
    let base = json!(["Subtract", ["Multiply", 2, "x"], 3]);
    for (body, lower, upper, expected) in [
        (json!(["Divide", 2, base]), 2, 3, json!(["Ln", {"num":"3"}])),
        (
            json!(["Divide", 2, base]),
            0,
            1,
            json!(["Ln", ["Rational", {"num":"1"}, {"num":"3"}]]),
        ),
        (json!(["Divide", 2, base]), 1, 0, json!(["Ln", {"num":"3"}])),
        (
            json!(["Power", base, -1]),
            2,
            3,
            json!(["Multiply", ["Rational", {"num":"1"}, {"num":"2"}], ["Ln", {"num":"3"}]]),
        ),
        (json!(["Divide", 2, base]), 1, 1, json!({"num":"0"})),
    ] {
        let original = load(json!(["Integrate", body, ["Tuple", "x", lower, upper]]));
        let exchange = export(original.project(), 1).unwrap();
        let xml = symbio_core::openmath::export(original.project(), 1).unwrap();
        for core in [
            original,
            import(&to_bytes(&exchange).unwrap()).unwrap(),
            symbio_core::openmath::import(&xml).unwrap(),
        ] {
            let project = core.project();
            let output = project.current().cells[0].output.as_ref().unwrap();
            assert_eq!(output.precision, "exact");
            assert_eq!(
                encode(&project.graph, output.root.unwrap()).unwrap(),
                expected
            );
            assert_eq!(export(project, 1).unwrap().expression, exchange.expression);
        }
    }

    for (lower, upper, error) in [
        (json!(0), json!(2), "domain_error"),
        (json!(2), json!(0), "domain_error"),
        (json!(0), json!(["Rational", 3, 2]), "domain_error"),
        (json!(["Rational", 3, 2]), json!(2), "domain_error"),
        (json!(1), json!("y"), "unsupported"),
    ] {
        let core = load(json!([
            "Integrate",
            ["Divide", 2, base],
            ["Tuple", "x", lower, upper]
        ]));
        let cell = &core.project().current().cells[0];
        assert!(cell.output.is_none());
        assert_eq!(cell.calculation_error.as_deref(), Some(error));
    }
}

#[test]
fn two_distinct_linear_factors_integrate_by_partial_fractions() {
    let denominator = json!(["Multiply", "x", ["Subtract", "x", 1]]);
    let expression = |numerator, lower, upper| {
        json!([
            "Integrate",
            ["Divide", numerator, denominator],
            ["Tuple", "x", lower, upper]
        ])
    };
    for (numerator, lower, upper, expected) in [
        (
            json!(1),
            2,
            3,
            json!([
                "Add",
                ["Multiply", -1, ["Ln", ["Rational", 3, 2]]],
                ["Ln", 2]
            ]),
        ),
        (
            json!(1),
            -2,
            -1,
            json!([
                "Add",
                ["Multiply", -1, ["Ln", ["Rational", 1, 2]]],
                ["Ln", ["Rational", 2, 3]]
            ]),
        ),
        (json!(["Power", "x", 2]), 2, 3, json!(["Add", 1, ["Ln", 2]])),
    ] {
        let original = load(expression(numerator, json!(lower), json!(upper)));
        let mathjson = export(original.project(), 1).unwrap();
        let openmath = symbio_core::openmath::export(original.project(), 1).unwrap();
        let expected = load(expected);
        let encoded_result = |core: &AppCore| {
            let project = core.project();
            let output = project.current().cells[0].output.as_ref().unwrap();
            assert_eq!(output.precision, "exact");
            encode(&project.graph, output.root.unwrap()).unwrap()
        };
        for core in [
            original,
            import(&to_bytes(&mathjson).unwrap()).unwrap(),
            symbio_core::openmath::import(&openmath).unwrap(),
        ] {
            assert_eq!(encoded_result(&core), encoded_result(&expected));
            assert_eq!(
                export(core.project(), 1).unwrap().expression,
                mathjson.expression
            );
        }
    }

    let between = load(json!([
        "Integrate",
        [
            "Divide",
            1,
            [
                "Multiply",
                ["Add", ["Multiply", 2, "x"], 1],
                ["Subtract", "x", 1]
            ]
        ],
        ["Tuple", "x", 0, ["Rational", 1, 2]]
    ]));
    let expected = load(json!([
        "Add",
        ["Multiply", ["Rational", -1, 3], ["Ln", 2]],
        ["Multiply", ["Rational", 1, 3], ["Ln", ["Rational", 1, 2]]]
    ]));
    assert_eq!(
        between.snapshot().cells[0].result_text,
        expected.snapshot().cells[0].result_text
    );
    assert!(between.snapshot().cells[0].result_text.is_some());

    for (numerator, lower, upper) in [
        (json!(1), -1, 2),
        (json!(1), 2, -1),
        (json!(1), 0, 0),
        (json!(1), 1, 2),
        (json!(1), -1, 0),
        (json!("x"), -1, 0),
    ] {
        let core = load(expression(numerator, json!(lower), json!(upper)));
        let cell = &core.project().current().cells[0];
        assert!(cell.output.is_none());
        assert_eq!(cell.calculation_error.as_deref(), Some("domain_error"));
    }
}

#[test]
fn three_distinct_linear_factors_integrate_by_partial_fractions() {
    let first = json!(["Multiply", 2, "x"]);
    let second = json!(["Subtract", "x", 1]);
    let third = json!(["Subtract", "x", 2]);
    let left_grouped = json!(["Multiply", ["Multiply", first, second], third]);
    let right_grouped = json!(["Multiply", first, ["Multiply", second, third]]);
    let expression = |numerator, denominator, lower, upper| {
        json!([
            "Integrate",
            ["Divide", numerator, denominator],
            ["Tuple", "x", lower, upper]
        ])
    };
    let first_log = json!(["Multiply", ["Rational", 1, 4], ["Ln", ["Rational", 4, 3]]]);
    let second_log = json!(["Multiply", ["Rational", -1, 2], ["Ln", ["Rational", 3, 2]]]);
    let third_log = json!(["Multiply", ["Rational", 1, 4], ["Ln", 2]]);
    let proper = json!(["Add", ["Add", first_log, second_log], third_log]);
    for (numerator, denominator, expected) in [
        (json!(1), left_grouped.clone(), proper.clone()),
        (json!(1), right_grouped, proper),
        (
            json!(["Multiply", 2, ["Power", "x", 3]]),
            left_grouped.clone(),
            json!([
                "Add",
                1,
                [
                    "Add",
                    ["Multiply", -1, ["Ln", ["Rational", 3, 2]]],
                    ["Multiply", 4, ["Ln", 2]]
                ]
            ]),
        ),
    ] {
        let original = load(expression(numerator, denominator, 3, 4));
        let mathjson = export(original.project(), 1).unwrap();
        let xml = symbio_core::openmath::export(original.project(), 1).unwrap();
        let exact_result = |core: &AppCore| {
            let project = core.project();
            let output = project.current().cells[0].output.as_ref().unwrap();
            assert_eq!(output.precision, "exact");
            encode(&project.graph, output.root.unwrap()).unwrap()
        };
        let expected = exact_result(&load(expected));
        for core in [
            original,
            import(&to_bytes(&mathjson).unwrap()).unwrap(),
            symbio_core::openmath::import(&xml).unwrap(),
        ] {
            assert_eq!(exact_result(&core), expected);
            assert_eq!(
                export(core.project(), 1).unwrap().expression,
                mathjson.expression
            );
        }
    }
    for (numerator, lower, upper) in [
        (json!(1), -1, 3),
        (json!(1), 3, -1),
        (json!("x"), -1, 0),
        (json!(1), 1, 1),
        (json!(1), 3, 2),
    ] {
        let core = load(expression(numerator, left_grouped.clone(), lower, upper));
        let cell = &core.project().current().cells[0];
        assert!(cell.output.is_none());
        assert_eq!(cell.calculation_error.as_deref(), Some("domain_error"));
    }
}

#[test]
fn four_distinct_linear_factors_integrate_by_partial_fractions() {
    let second = json!(["Subtract", "x", 1]);
    let third = json!(["Subtract", "x", 2]);
    let fourth = json!(["Subtract", "x", 3]);
    let grouped = json!([
        "Multiply",
        ["Multiply", "x", second],
        ["Multiply", third, fourth]
    ]);
    let left = json!([
        "Multiply",
        ["Multiply", ["Multiply", "x", second], third],
        fourth
    ]);
    let right = json!([
        "Multiply",
        "x",
        ["Multiply", second, ["Multiply", third, fourth]]
    ]);
    let integral = |numerator, denominator, lower, upper| {
        json!([
            "Integrate",
            ["Divide", numerator, denominator],
            ["Tuple", "x", lower, upper]
        ])
    };
    let expected = load(json!([
        "Add",
        [
            "Add",
            [
                "Add",
                ["Multiply", ["Rational", -1, 6], ["Ln", ["Rational", 5, 4]]],
                ["Multiply", ["Rational", 1, 2], ["Ln", ["Rational", 4, 3]]]
            ],
            ["Multiply", ["Rational", -1, 2], ["Ln", ["Rational", 3, 2]]]
        ],
        ["Multiply", ["Rational", 1, 6], ["Ln", 2]]
    ]));
    let exact_result = |core: &AppCore| {
        let project = core.project();
        let output = project.current().cells[0].output.as_ref().unwrap();
        assert_eq!(output.precision, "exact");
        encode(&project.graph, output.root.unwrap()).unwrap()
    };
    let expected = exact_result(&expected);
    for denominator in [left, right, grouped.clone()] {
        let original = load(integral(json!(1), denominator, 4, 5));
        let mathjson = export(original.project(), 1).unwrap();
        let openmath = symbio_core::openmath::export(original.project(), 1).unwrap();
        for core in [
            original,
            import(&to_bytes(&mathjson).unwrap()).unwrap(),
            symbio_core::openmath::import(&openmath).unwrap(),
        ] {
            assert_eq!(exact_result(&core), expected);
            assert_eq!(
                export(core.project(), 1).unwrap().expression,
                mathjson.expression
            );
        }
    }

    // Check each root individually at an endpoint and both traversal directions.
    for (numerator, lower, upper) in [
        (json!("x"), -1, 0),
        (json!(1), 1, 1),
        (json!(1), 2, 2),
        (json!(1), 4, 3),
        (json!(1), -1, 4),
        (json!(1), 4, -1),
    ] {
        let core = load(integral(numerator, grouped.clone(), lower, upper));
        let cell = &core.project().current().cells[0];
        assert!(cell.output.is_none());
        assert_eq!(cell.calculation_error.as_deref(), Some("domain_error"));
    }
}

#[test]
fn five_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[(1, 24), (-1, 6), (1, 4), (-1, 6), (1, 24)]);
}

#[test]
fn six_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 120),
        (1, 24),
        (-1, 12),
        (1, 12),
        (-1, 24),
        (1, 120),
    ]);
}

#[test]
fn seven_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 720),
        (-1, 120),
        (1, 48),
        (-1, 36),
        (1, 48),
        (-1, 120),
        (1, 720),
    ]);
}

#[test]
fn eight_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 5040),
        (1, 720),
        (-1, 240),
        (1, 144),
        (-1, 144),
        (1, 240),
        (-1, 720),
        (1, 5040),
    ]);
}

#[test]
fn nine_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 40320),
        (-1, 5040),
        (1, 1440),
        (-1, 720),
        (1, 576),
        (-1, 720),
        (1, 1440),
        (-1, 5040),
        (1, 40320),
    ]);
}

#[test]
fn ten_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 362880),
        (1, 40320),
        (-1, 10080),
        (1, 4320),
        (-1, 2880),
        (1, 2880),
        (-1, 4320),
        (1, 10080),
        (-1, 40320),
        (1, 362880),
    ]);
}

#[test]
fn eleven_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 3628800),
        (-1, 362880),
        (1, 80640),
        (-1, 30240),
        (1, 17280),
        (-1, 14400),
        (1, 17280),
        (-1, 30240),
        (1, 80640),
        (-1, 362880),
        (1, 3628800),
    ]);
}

#[test]
fn twelve_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 39916800),
        (1, 3628800),
        (-1, 725760),
        (1, 241920),
        (-1, 120960),
        (1, 86400),
        (-1, 86400),
        (1, 120960),
        (-1, 241920),
        (1, 725760),
        (-1, 3628800),
        (1, 39916800),
    ]);
}

#[test]
fn thirteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 479001600),
        (-1, 39916800),
        (1, 7257600),
        (-1, 2177280),
        (1, 967680),
        (-1, 604800),
        (1, 518400),
        (-1, 604800),
        (1, 967680),
        (-1, 2177280),
        (1, 7257600),
        (-1, 39916800),
        (1, 479001600),
    ]);
}

#[test]
fn fourteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 6227020800),
        (1, 479001600),
        (-1, 79833600),
        (1, 21772800),
        (-1, 8709120),
        (1, 4838400),
        (-1, 3628800),
        (1, 3628800),
        (-1, 4838400),
        (1, 8709120),
        (-1, 21772800),
        (1, 79833600),
        (-1, 479001600),
        (1, 6227020800),
    ]);
}

#[test]
fn fifteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 87178291200),
        (-1, 6227020800),
        (1, 958003200),
        (-1, 239500800),
        (1, 87091200),
        (-1, 43545600),
        (1, 29030400),
        (-1, 25401600),
        (1, 29030400),
        (-1, 43545600),
        (1, 87091200),
        (-1, 239500800),
        (1, 958003200),
        (-1, 6227020800),
        (1, 87178291200),
    ]);
}

#[test]
fn sixteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 1_307_674_368_000),
        (1, 87_178_291_200),
        (-1, 12_454_041_600),
        (1, 2_874_009_600),
        (-1, 958_003_200),
        (1, 435_456_000),
        (-1, 261_273_600),
        (1, 203_212_800),
        (-1, 203_212_800),
        (1, 261_273_600),
        (-1, 435_456_000),
        (1, 958_003_200),
        (-1, 2_874_009_600),
        (1, 12_454_041_600),
        (-1, 87_178_291_200),
        (1, 1_307_674_368_000),
    ]);
}

#[test]
fn seventeen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 20_922_789_888_000),
        (-1, 1_307_674_368_000),
        (1, 174_356_582_400),
        (-1, 37_362_124_800),
        (1, 11_496_038_400),
        (-1, 4_790_016_000),
        (1, 2_612_736_000),
        (-1, 1_828_915_200),
        (1, 1_625_702_400),
        (-1, 1_828_915_200),
        (1, 2_612_736_000),
        (-1, 4_790_016_000),
        (1, 11_496_038_400),
        (-1, 37_362_124_800),
        (1, 174_356_582_400),
        (-1, 1_307_674_368_000),
        (1, 20_922_789_888_000),
    ]);
}

#[test]
fn eighteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 355_687_428_096_000),
        (1, 20_922_789_888_000),
        (-1, 2_615_348_736_000),
        (1, 523_069_747_200),
        (-1, 149_448_499_200),
        (1, 57_480_192_000),
        (-1, 28_740_096_000),
        (1, 18_289_152_000),
        (-1, 14_631_321_600),
        (1, 14_631_321_600),
        (-1, 18_289_152_000),
        (1, 28_740_096_000),
        (-1, 57_480_192_000),
        (1, 149_448_499_200),
        (-1, 523_069_747_200),
        (1, 2_615_348_736_000),
        (-1, 20_922_789_888_000),
        (1, 355_687_428_096_000),
    ]);
}

#[test]
fn nineteen_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 6_402_373_705_728_000),
        (-1, 355_687_428_096_000),
        (1, 41_845_579_776_000),
        (-1, 7_846_046_208_000),
        (1, 2_092_278_988_800),
        (-1, 747_242_496_000),
        (1, 344_881_152_000),
        (-1, 201_180_672_000),
        (1, 146_313_216_000),
        (-1, 131_681_894_400),
        (1, 146_313_216_000),
        (-1, 201_180_672_000),
        (1, 344_881_152_000),
        (-1, 747_242_496_000),
        (1, 2_092_278_988_800),
        (-1, 7_846_046_208_000),
        (1, 41_845_579_776_000),
        (-1, 355_687_428_096_000),
        (1, 6_402_373_705_728_000),
    ]);
}

#[test]
fn twenty_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 121_645_100_408_832_000),
        (1, 6_402_373_705_728_000),
        (-1, 711_374_856_192_000),
        (1, 125_536_739_328_000),
        (-1, 31_384_184_832_000),
        (1, 10_461_394_944_000),
        (-1, 4_483_454_976_000),
        (1, 2_414_168_064_000),
        (-1, 1_609_445_376_000),
        (1, 1_316_818_944_000),
        (-1, 1_316_818_944_000),
        (1, 1_609_445_376_000),
        (-1, 2_414_168_064_000),
        (1, 4_483_454_976_000),
        (-1, 10_461_394_944_000),
        (1, 31_384_184_832_000),
        (-1, 125_536_739_328_000),
        (1, 711_374_856_192_000),
        (-1, 6_402_373_705_728_000),
        (1, 121_645_100_408_832_000),
    ]);
}

#[test]
fn twenty_one_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 2_432_902_008_176_640_000),
        (-1, 121_645_100_408_832_000),
        (1, 12_804_747_411_456_000),
        (-1, 2_134_124_568_576_000),
        (1, 502_146_957_312_000),
        (-1, 156_920_924_160_000),
        (1, 62_768_369_664_000),
        (-1, 31_384_184_832_000),
        (1, 19_313_344_512_000),
        (-1, 14_485_008_384_000),
        (1, 13_168_189_440_000),
        (-1, 14_485_008_384_000),
        (1, 19_313_344_512_000),
        (-1, 31_384_184_832_000),
        (1, 62_768_369_664_000),
        (-1, 156_920_924_160_000),
        (1, 502_146_957_312_000),
        (-1, 2_134_124_568_576_000),
        (1, 12_804_747_411_456_000),
        (-1, 121_645_100_408_832_000),
        (1, 2_432_902_008_176_640_000),
    ]);
}

#[test]
fn twenty_two_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 51_090_942_171_709_440_000),
        (1, 2_432_902_008_176_640_000),
        (-1, 243_290_200_817_664_000),
        (1, 38_414_242_234_368_000),
        (-1, 8_536_498_274_304_000),
        (1, 2_510_734_786_560_000),
        (-1, 941_525_544_960_000),
        (1, 439_378_587_648_000),
        (-1, 251_073_478_656_000),
        (1, 173_820_100_608_000),
        (-1, 144_850_083_840_000),
        (1, 144_850_083_840_000),
        (-1, 173_820_100_608_000),
        (1, 251_073_478_656_000),
        (-1, 439_378_587_648_000),
        (1, 941_525_544_960_000),
        (-1, 2_510_734_786_560_000),
        (1, 8_536_498_274_304_000),
        (-1, 38_414_242_234_368_000),
        (1, 243_290_200_817_664_000),
        (-1, 2_432_902_008_176_640_000),
        (1, 51_090_942_171_709_440_000),
    ]);
}

#[test]
fn twenty_three_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 1_124_000_727_777_607_680_000),
        (-1, 51_090_942_171_709_440_000),
        (1, 4_865_804_016_353_280_000),
        (-1, 729_870_602_452_992_000),
        (1, 153_656_968_937_472_000),
        (-1, 42_682_491_371_520_000),
        (1, 15_064_408_719_360_000),
        (-1, 6_590_678_814_720_000),
        (1, 3_515_028_701_184_000),
        (-1, 2_259_661_307_904_000),
        (1, 1_738_201_006_080_000),
        (-1, 1_593_350_922_240_000),
        (1, 1_738_201_006_080_000),
        (-1, 2_259_661_307_904_000),
        (1, 3_515_028_701_184_000),
        (-1, 6_590_678_814_720_000),
        (1, 15_064_408_719_360_000),
        (-1, 42_682_491_371_520_000),
        (1, 153_656_968_937_472_000),
        (-1, 729_870_602_452_992_000),
        (1, 4_865_804_016_353_280_000),
        (-1, 51_090_942_171_709_440_000),
        (1, 1_124_000_727_777_607_680_000),
    ]);
}

#[test]
fn twenty_four_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 25_852_016_738_884_976_640_000),
        (1, 1_124_000_727_777_607_680_000),
        (-1, 102_181_884_343_418_880_000),
        (1, 14_597_412_049_059_840_000),
        (-1, 2_919_482_409_811_968_000),
        (1, 768_284_844_687_360_000),
        (-1, 256_094_948_229_120_000),
        (1, 105_450_861_035_520_000),
        (-1, 52_725_430_517_760_000),
        (1, 31_635_258_310_656_000),
        (-1, 22_596_613_079_040_000),
        (1, 19_120_211_066_880_000),
        (-1, 19_120_211_066_880_000),
        (1, 22_596_613_079_040_000),
        (-1, 31_635_258_310_656_000),
        (1, 52_725_430_517_760_000),
        (-1, 105_450_861_035_520_000),
        (1, 256_094_948_229_120_000),
        (-1, 768_284_844_687_360_000),
        (1, 2_919_482_409_811_968_000),
        (-1, 14_597_412_049_059_840_000),
        (1, 102_181_884_343_418_880_000),
        (-1, 1_124_000_727_777_607_680_000),
        (1, 25_852_016_738_884_976_640_000),
    ]);
}

#[test]
fn twenty_five_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 620_448_401_733_239_439_360_000),
        (-1, 25_852_016_738_884_976_640_000),
        (1, 2_248_001_455_555_215_360_000),
        (-1, 306_545_653_030_256_640_000),
        (1, 58_389_648_196_239_360_000),
        (-1, 14_597_412_049_059_840_000),
        (1, 4_609_709_068_124_160_000),
        (-1, 1_792_664_637_603_840_000),
        (1, 843_606_888_284_160_000),
        (-1, 474_528_874_659_840_000),
        (1, 316_352_583_106_560_000),
        (-1, 248_562_743_869_440_000),
        (1, 229_442_532_802_560_000),
        (-1, 248_562_743_869_440_000),
        (1, 316_352_583_106_560_000),
        (-1, 474_528_874_659_840_000),
        (1, 843_606_888_284_160_000),
        (-1, 1_792_664_637_603_840_000),
        (1, 4_609_709_068_124_160_000),
        (-1, 14_597_412_049_059_840_000),
        (1, 58_389_648_196_239_360_000),
        (-1, 306_545_653_030_256_640_000),
        (1, 2_248_001_455_555_215_360_000),
        (-1, 25_852_016_738_884_976_640_000),
        (1, 620_448_401_733_239_439_360_000),
    ]);
}

#[test]
fn twenty_six_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 15_511_210_043_330_985_984_000_000),
        (1, 620_448_401_733_239_439_360_000),
        (-1, 51_704_033_477_769_953_280_000),
        (1, 6_744_004_366_665_646_080_000),
        (-1, 1_226_182_612_121_026_560_000),
        (1, 291_948_240_981_196_800_000),
        (-1, 87_584_472_294_359_040_000),
        (1, 32_267_963_476_869_120_000),
        (-1, 14_341_317_100_830_720_000),
        (1, 7_592_461_994_557_440_000),
        (-1, 4_745_288_746_598_400_000),
        (1, 3_479_878_414_172_160_000),
        (-1, 2_982_752_926_433_280_000),
        (1, 2_982_752_926_433_280_000),
        (-1, 3_479_878_414_172_160_000),
        (1, 4_745_288_746_598_400_000),
        (-1, 7_592_461_994_557_440_000),
        (1, 14_341_317_100_830_720_000),
        (-1, 32_267_963_476_869_120_000),
        (1, 87_584_472_294_359_040_000),
        (-1, 291_948_240_981_196_800_000),
        (1, 1_226_182_612_121_026_560_000),
        (-1, 6_744_004_366_665_646_080_000),
        (1, 51_704_033_477_769_953_280_000),
        (-1, 620_448_401_733_239_439_360_000),
        (1, 15_511_210_043_330_985_984_000_000),
    ]);
}

#[test]
fn twenty_seven_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 403_291_461_126_605_635_584_000_000),
        (-1, 15_511_210_043_330_985_984_000_000),
        (1, 1_240_896_803_466_478_878_720_000),
        (-1, 155_112_100_433_309_859_840_000),
        (1, 26_976_017_466_662_584_320_000),
        (-1, 6_130_913_060_605_132_800_000),
        (1, 1_751_689_445_887_180_800_000),
        (-1, 613_091_306_060_513_280_000),
        (1, 258_143_707_814_952_960_000),
        (-1, 129_071_853_907_476_480_000),
        (1, 75_924_619_945_574_400_000),
        (-1, 52_198_176_212_582_400_000),
        (1, 41_758_540_970_065_920_000),
        (-1, 38_775_788_043_632_640_000),
        (1, 41_758_540_970_065_920_000),
        (-1, 52_198_176_212_582_400_000),
        (1, 75_924_619_945_574_400_000),
        (-1, 129_071_853_907_476_480_000),
        (1, 258_143_707_814_952_960_000),
        (-1, 613_091_306_060_513_280_000),
        (1, 1_751_689_445_887_180_800_000),
        (-1, 6_130_913_060_605_132_800_000),
        (1, 26_976_017_466_662_584_320_000),
        (-1, 155_112_100_433_309_859_840_000),
        (1, 1_240_896_803_466_478_878_720_000),
        (-1, 15_511_210_043_330_985_984_000_000),
        (1, 403_291_461_126_605_635_584_000_000),
    ]);
}

#[test]
fn twenty_eight_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 10_888_869_450_418_352_160_768_000_000),
        (1, 403_291_461_126_605_635_584_000_000),
        (-1, 31_022_420_086_661_971_968_000_000),
        (1, 3_722_690_410_399_436_636_160_000),
        (-1, 620_448_401_733_239_439_360_000),
        (1, 134_880_087_333_312_921_600_000),
        (-1, 36_785_478_363_630_796_800_000),
        (1, 12_261_826_121_210_265_600_000),
        (-1, 4_904_730_448_484_106_240_000),
        (1, 2_323_293_370_334_576_640_000),
        (-1, 1_290_718_539_074_764_800_000),
        (1, 835_170_819_401_318_400_000),
        (-1, 626_378_114_550_988_800_000),
        (1, 542_861_032_610_856_960_000),
        (-1, 542_861_032_610_856_960_000),
        (1, 626_378_114_550_988_800_000),
        (-1, 835_170_819_401_318_400_000),
        (1, 1_290_718_539_074_764_800_000),
        (-1, 2_323_293_370_334_576_640_000),
        (1, 4_904_730_448_484_106_240_000),
        (-1, 12_261_826_121_210_265_600_000),
        (1, 36_785_478_363_630_796_800_000),
        (-1, 134_880_087_333_312_921_600_000),
        (1, 620_448_401_733_239_439_360_000),
        (-1, 3_722_690_410_399_436_636_160_000),
        (1, 31_022_420_086_661_971_968_000_000),
        (-1, 403_291_461_126_605_635_584_000_000),
        (1, 10_888_869_450_418_352_160_768_000_000),
    ]);
}

#[test]
fn twenty_nine_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 304_888_344_611_713_860_501_504_000_000),
        (-1, 10_888_869_450_418_352_160_768_000_000),
        (1, 806_582_922_253_211_271_168_000_000),
        (-1, 93_067_260_259_985_915_904_000_000),
        (1, 14_890_761_641_597_746_544_640_000),
        (-1, 3_102_242_008_666_197_196_800_000),
        (1, 809_280_523_999_877_529_600_000),
        (-1, 257_498_348_545_415_577_600_000),
        (1, 98_094_608_969_682_124_800_000),
        (-1, 44_142_574_036_356_956_160_000),
        (1, 23_232_933_703_345_766_400_000),
        (-1, 14_197_903_929_822_412_800_000),
        (1, 10_022_049_832_815_820_800_000),
        (-1, 8_142_915_489_162_854_400_000),
        (1, 7_600_054_456_551_997_440_000),
        (-1, 8_142_915_489_162_854_400_000),
        (1, 10_022_049_832_815_820_800_000),
        (-1, 14_197_903_929_822_412_800_000),
        (1, 23_232_933_703_345_766_400_000),
        (-1, 44_142_574_036_356_956_160_000),
        (1, 98_094_608_969_682_124_800_000),
        (-1, 257_498_348_545_415_577_600_000),
        (1, 809_280_523_999_877_529_600_000),
        (-1, 3_102_242_008_666_197_196_800_000),
        (1, 14_890_761_641_597_746_544_640_000),
        (-1, 93_067_260_259_985_915_904_000_000),
        (1, 806_582_922_253_211_271_168_000_000),
        (-1, 10_888_869_450_418_352_160_768_000_000),
        (1, 304_888_344_611_713_860_501_504_000_000),
    ]);
}

#[test]
fn thirty_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 8_841_761_993_739_701_954_543_616_000_000),
        (1, 304_888_344_611_713_860_501_504_000_000),
        (-1, 21_777_738_900_836_704_321_536_000_000),
        (1, 2_419_748_766_759_633_813_504_000_000),
        (-1, 372_269_041_039_943_663_616_000_000),
        (1, 74_453_808_207_988_732_723_200_000),
        (-1, 18_613_452_051_997_183_180_800_000),
        (1, 5_664_963_667_999_142_707_200_000),
        (-1, 2_059_986_788_363_324_620_800_000),
        (1, 882_851_480_727_139_123_200_000),
        (-1, 441_425_740_363_569_561_600_000),
        (1, 255_562_270_736_803_430_400_000),
        (-1, 170_374_847_157_868_953_600_000),
        (1, 130_286_647_826_605_670_400_000),
        (-1, 114_000_816_848_279_961_600_000),
        (1, 114_000_816_848_279_961_600_000),
        (-1, 130_286_647_826_605_670_400_000),
        (1, 170_374_847_157_868_953_600_000),
        (-1, 255_562_270_736_803_430_400_000),
        (1, 441_425_740_363_569_561_600_000),
        (-1, 882_851_480_727_139_123_200_000),
        (1, 2_059_986_788_363_324_620_800_000),
        (-1, 5_664_963_667_999_142_707_200_000),
        (1, 18_613_452_051_997_183_180_800_000),
        (-1, 74_453_808_207_988_732_723_200_000),
        (1, 372_269_041_039_943_663_616_000_000),
        (-1, 2_419_748_766_759_633_813_504_000_000),
        (1, 21_777_738_900_836_704_321_536_000_000),
        (-1, 304_888_344_611_713_860_501_504_000_000),
        (1, 8_841_761_993_739_701_954_543_616_000_000),
    ]);
}

#[test]
fn thirty_one_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (1, 265_252_859_812_191_058_636_308_480_000_000),
        (-1, 8_841_761_993_739_701_954_543_616_000_000),
        (1, 609_776_689_223_427_721_003_008_000_000),
        (-1, 65_333_216_702_510_112_964_608_000_000),
        (1, 9_678_995_067_038_535_254_016_000_000),
        (-1, 1_861_345_205_199_718_318_080_000_000),
        (1, 446_722_849_247_932_396_339_200_000),
        (-1, 130_294_164_363_980_282_265_600_000),
        (1, 45_319_709_343_993_141_657_600_000),
        (-1, 18_539_881_095_269_921_587_200_000),
        (1, 8_828_514_807_271_391_232_000_000),
        (-1, 4_855_683_143_999_265_177_600_000),
        (1, 3_066_747_248_841_641_164_800_000),
        (-1, 2_214_873_013_052_296_396_800_000),
        (1, 1_824_013_069_572_479_385_600_000),
        (-1, 1_710_012_252_724_199_424_000_000),
        (1, 1_824_013_069_572_479_385_600_000),
        (-1, 2_214_873_013_052_296_396_800_000),
        (1, 3_066_747_248_841_641_164_800_000),
        (-1, 4_855_683_143_999_265_177_600_000),
        (1, 8_828_514_807_271_391_232_000_000),
        (-1, 18_539_881_095_269_921_587_200_000),
        (1, 45_319_709_343_993_141_657_600_000),
        (-1, 130_294_164_363_980_282_265_600_000),
        (1, 446_722_849_247_932_396_339_200_000),
        (-1, 1_861_345_205_199_718_318_080_000_000),
        (1, 9_678_995_067_038_535_254_016_000_000),
        (-1, 65_333_216_702_510_112_964_608_000_000),
        (1, 609_776_689_223_427_721_003_008_000_000),
        (-1, 8_841_761_993_739_701_954_543_616_000_000),
        (1, 265_252_859_812_191_058_636_308_480_000_000),
    ]);
}

#[test]
fn thirty_two_distinct_linear_factors_integrate_by_partial_fractions() {
    check_distinct_linear_factor_integral(&[
        (-1, 8_222_838_654_177_922_817_725_562_880_000_000),
        (1, 265_252_859_812_191_058_636_308_480_000_000),
        (-1, 17_683_523_987_479_403_909_087_232_000_000),
        (1, 1_829_330_067_670_283_163_009_024_000_000),
        (-1, 261_332_866_810_040_451_858_432_000_000),
        (1, 48_394_975_335_192_676_270_080_000_000),
        (-1, 11_168_071_231_198_309_908_480_000_000),
        (1, 3_127_059_944_735_526_774_374_400_000),
        (-1, 1_042_353_314_911_842_258_124_800_000),
        (1, 407_877_384_095_938_274_918_400_000),
        (-1, 185_398_810_952_699_215_872_000_000),
        (1, 97_113_662_879_985_303_552_000_000),
        (-1, 58_268_197_727_991_182_131_200_000),
        (1, 39_867_714_234_941_335_142_400_000),
        (-1, 31_008_222_182_732_149_555_200_000),
        (1, 27_360_196_043_587_190_784_000_000),
        (-1, 27_360_196_043_587_190_784_000_000),
        (1, 31_008_222_182_732_149_555_200_000),
        (-1, 39_867_714_234_941_335_142_400_000),
        (1, 58_268_197_727_991_182_131_200_000),
        (-1, 97_113_662_879_985_303_552_000_000),
        (1, 185_398_810_952_699_215_872_000_000),
        (-1, 407_877_384_095_938_274_918_400_000),
        (1, 1_042_353_314_911_842_258_124_800_000),
        (-1, 3_127_059_944_735_526_774_374_400_000),
        (1, 11_168_071_231_198_309_908_480_000_000),
        (-1, 48_394_975_335_192_676_270_080_000_000),
        (1, 261_332_866_810_040_451_858_432_000_000),
        (-1, 1_829_330_067_670_283_163_009_024_000_000),
        (1, 17_683_523_987_479_403_909_087_232_000_000),
        (-1, 265_252_859_812_191_058_636_308_480_000_000),
        (1, 8_222_838_654_177_922_817_725_562_880_000_000),
    ]);
}

// The fixture uses 1 / (x (x-1) ... (x-n+1)) on [n, n+1].
// The supplied coefficients are the independent expected partial fractions.
fn check_distinct_linear_factor_integral(coefficients: &[(i64, i128)]) {
    let lower = coefficients.len() as i64;
    let upper = lower + 1;
    let factors: Vec<_> = (0..lower)
        .map(|root| {
            if root == 0 {
                json!("x")
            } else {
                json!(["Subtract", "x", root])
            }
        })
        .collect();
    let expression = |numerator, denominator, lower, upper| {
        json!([
            "Integrate",
            ["Divide", numerator, denominator],
            ["Tuple", "x", lower, upper]
        ])
    };
    let multiply = |left, right| json!(["Multiply", left, right]);
    let grouped = multiply(
        multiply(factors[0].clone(), factors[1].clone()),
        factors[2..]
            .iter()
            .rev()
            .cloned()
            .reduce(|right, left| multiply(left, right))
            .unwrap(),
    );
    let left_grouped = factors.into_iter().reduce(multiply).unwrap();
    let logarithms = coefficients
        .iter()
        .enumerate()
        .map(|(root, &(coefficient, divisor))| {
            let root = root as i64;
            json!([
                "Multiply",
                ["Rational", coefficient, {"num": divisor.to_string()}],
                ["Ln", ["Rational", upper - root, lower - root]]
            ])
        })
        .reduce(|left, right| json!(["Add", left, right]))
        .unwrap();
    let exact_result = |core: &AppCore| {
        let project = core.project();
        let output = project.current().cells[0].output.as_ref().unwrap();
        assert_eq!(output.precision, "exact");
        encode(&project.graph, output.root.unwrap()).unwrap()
    };
    // Compare the expected symbolic sum directly in the SEG. Importing it as
    // a new cell would also exercise the LaTeX editor limits for long sums.
    let mut expected_graph = graph::Graph::default();
    let expected_root = decode(&mut expected_graph, &logarithms).unwrap();
    let expected_root =
        algebra::simplify(&mut expected_graph, expected_root, &Default::default()).unwrap();
    let expected = encode(&expected_graph, expected_root).unwrap();
    for denominator in [grouped.clone(), left_grouped] {
        let original = load(expression(
            json!(1),
            denominator,
            json!(lower),
            json!(upper),
        ));
        let original_mathjson = export(original.project(), 1).unwrap();
        let openmath = symbio_core::openmath::export(original.project(), 1).unwrap();
        for core in [
            original,
            import(&to_bytes(&original_mathjson).unwrap()).unwrap(),
            symbio_core::openmath::import(&openmath).unwrap(),
        ] {
            assert_eq!(exact_result(&core), expected);
            assert_eq!(
                export(core.project(), 1).unwrap().expression,
                original_mathjson.expression
            );
        }
    }

    let last_pole = lower - 1;
    let before_last_pole = json!(["Rational", 2 * last_pole - 1, 2]);
    let singular_intervals = [
        (json!("x"), json!(-1), json!(0)),
        (json!(1), json!(last_pole), json!(lower)),
        (json!(1), before_last_pole.clone(), json!(lower)),
        (json!(1), json!(lower), before_last_pole),
    ];
    for (numerator, lower, upper) in singular_intervals
        .into_iter()
        .chain((1..last_pole).map(|pole| (json!(1), json!(pole), json!(pole))))
    {
        let core = load(expression(numerator, grouped.clone(), lower, upper));
        let cell = &core.project().current().cells[0];
        assert!(cell.output.is_none());
        assert_eq!(cell.calculation_error.as_deref(), Some("domain_error"));
    }
}
