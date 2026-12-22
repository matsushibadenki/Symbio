use symbio_core::{
    Actor, AppCore, Command, ProjectStore, Request,
    wolfram::{self, Format},
};

#[test]
fn notebook_boxes_and_text_import_as_recalculable_cells() {
    let bytes = br#"(* Content-type: application/vnd.wolfram.mathematica *)
Notebook[{
  Cell["Numerical study", "Title"],
  Cell[TextData[{"Area ", StyleBox["example", Bold]}], "Text"],
  Cell[CellGroupData[{
    Cell[BoxData[RowBox[{"Integrate", "[", RowBox[{
      FractionBox[SuperscriptBox["x", "2"], "2"], ",",
      RowBox[{"{", RowBox[{"x", ",", "0", ",", "2"}], "}"}]
    }], "]"}]], "Input", CellLabel -> "In[1]:="],
    Cell[BoxData["999"], "Output"]
  }, Open]],
  Cell[BoxData[RowBox[{"Det", "[", RowBox[{"(", "\[NoBreak]",
    GridBox[{{"1", "2"}, {"3", "4"}}, GridBoxAlignment -> {"Columns" -> {{Center}}}],
    "\[NoBreak]", ")"}], "]"}]], "Input"],
  Cell[BoxData[InterpretationBox["1", Run["ignored"]]], "Input"],
  Cell["Use the imported integrand.", "Text"]
}, WindowSize -> {900, 700}, NotebookEventActions :> {Run["ignored"]}]
(* NotebookFileOutline
Notebook[{Cell[123, 456, 789, "Input"]}]
*)
"#;
    let result = wolfram::import(bytes, Format::Notebook, "Area study").unwrap();
    let snapshot = result.core.snapshot();
    assert_eq!(snapshot.name, "Area study");
    assert_eq!(result.skipped_inputs, 1);
    assert_eq!(snapshot.cells.len(), 2);
    assert_eq!(snapshot.cells[0].result_text.as_deref(), Some("4/3"));
    assert_eq!(snapshot.cells[1].result_text.as_deref(), Some("-2"));
    assert!(snapshot.cells[0].cell.note.contains("Area example"));
    assert!(snapshot.cells[1].cell.note.contains("InterpretationBox"));
    assert!(
        snapshot.cells[1]
            .cell
            .note
            .contains("Use the imported integrand.")
    );
}

#[test]
fn assignments_follow_source_order_and_roundtrip_as_live_references() {
    let source =
        b"(* outer (* inner *) *)\na = 1/3; b = a + 1\na = a + 2\nb + a\nu := Run[1]; u + 1\n";
    let result = wolfram::import(source, Format::Source, "Study").unwrap();
    assert_eq!(result.skipped_inputs, 2);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("study.symbio");
    let mut store = ProjectStore::open(path).unwrap();
    store.save(result.core.project()).unwrap();
    let mut core = AppCore::new(store.load().unwrap().unwrap()).unwrap();
    let before = core.snapshot();
    assert_eq!(before.cells.len(), 4);
    assert_eq!(before.cells[3].result_text.as_deref(), Some("11/3"));
    let after = core
        .apply(Request {
            expected_revision: before.revision,
            actor: Actor::Human,
            command: Command::Define {
                id: Some(1),
                name: "a".into(),
                source: "1/2".into(),
            },
        })
        .unwrap();
    assert_eq!(after.cells[3].result_text.as_deref(), Some("4"));
}

#[test]
fn wolfram_number_kinds_precedence_and_matrix_operations_are_preserved() {
    let source = b"-2^2; 2 x == 4; 9007199254740993; 1.2300`5*^-2;\nm = {{1,2},{3,4}}; Det[m . m]; MatrixPower[m,2]; m*m; m^2;";
    let result = wolfram::import(source, Format::Source, "Expressions").unwrap();
    let snapshot = result.core.snapshot();
    assert_eq!(result.skipped_inputs, 2);
    assert_eq!(snapshot.cells.len(), 7);
    assert_eq!(snapshot.cells[0].result_text.as_deref(), Some("-4"));
    assert!(snapshot.cells[1].cell.source.contains('='));
    assert_eq!(
        snapshot.cells[2].result_text.as_deref(),
        Some("9007199254740993")
    );
    assert!(snapshot.cells[3].cell.source.contains("1.2300e-2:5"));
    assert_eq!(snapshot.cells[5].result_text.as_deref(), Some("4"));
    assert!(snapshot.cells[6].cell.output.is_some());
}

#[test]
fn malformed_documents_and_source_without_convertible_input_are_rejected() {
    for source in [
        r#"Notebook[{Cell[BoxData["1"], "Input"]"#,
        r#"Run[Notebook[{Cell[BoxData["1"], "Input"]}]]"#,
        r#"Notebook[{Cell[BoxData["1"], "Output"]}]"#,
        r#"Notebook[{Cell[BoxData[DynamicBox[1]], "Input"]}]"#,
    ] {
        assert!(wolfram::import(source.as_bytes(), Format::Notebook, "Invalid").is_err());
    }
    assert!(wolfram::import(br#"Get["file.wl"]; x /. x -> 1"#, Format::Source, "Code").is_err());
}

#[test]
fn multiline_styled_input_and_calculus_templates_keep_formulas_and_notes() {
    let bytes = br#"Notebook[{
      Cell["\<\
A multiline research note with caf\:00e9.
\>", "Text"],
      Cell[TextData[{"Measure ", StyleBox["the area", Bold]}], "Item"],
      Cell[BoxData[{
        StyleBox[RowBox[{
          SubsuperscriptBox["\[Integral]", "0", "2"],
          RowBox[{SuperscriptBox["x", "2"], RowBox[{"\[DifferentialD]", "x"}]}]
        }], FontSize->16], "\[IndentingNewLine]",
        RowBox[{SubscriptBox["\[PartialD]", "x"], " ", SuperscriptBox["x", "3"]}],
        "\[IndentingNewLine]",
        InterpretationBox["99", Run["ignored"]],
        "\[IndentingNewLine]",
        RowBox[{"Echo", "[", RowBox[{"2", "+", "3"}], "]"}]
      }], "Input"],
      Cell[BoxData["999"], "Output"]
    }]"#;
    let imported = wolfram::import(bytes, Format::Notebook, "Study").unwrap();
    let s = imported.core.snapshot();
    assert_eq!(imported.skipped_inputs, 1);
    assert_eq!(s.cells.len(), 3);
    assert_eq!(s.cells[0].result_text.as_deref(), Some("8/3"));
    assert!(s.cells[0].cell.source.contains(r"\int"));
    assert!(
        s.cells[0]
            .cell
            .note
            .starts_with("A multiline research note with café.")
    );
    assert!(s.cells[0].cell.note.contains("Measure the area"));
    assert!(s.cells[1].cell.source.contains(r"\frac{d}"));
    assert!(
        s.cells[2]
            .cell
            .note
            .contains("Wolfram input requiring manual review")
    );
    assert_eq!(s.cells[2].result_text.as_deref(), Some("5"));
}
