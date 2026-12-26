//! Symbio's UI-independent owner: all operations are revision-checked transactions.
pub mod algebra;
pub mod cas;
pub mod collection;
pub mod comparison;
pub mod dependencies;
mod dilog;
pub mod exchange;
pub mod graph;
mod interval;
pub mod latex;
pub use interval::RationalInterval;
pub mod mathjson;
pub mod model;
pub mod openmath;
pub mod parser;
pub mod reproduction;
mod root_count;
mod storage;
pub mod structured;
pub mod substitution;
pub mod wolfram;
pub use model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub use storage::ProjectStore;
pub const ENGINE: &str = "symbio-rust/0.7.0";
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("configure a Python interpreter with SymPy")]
    CasUnavailable,
    #[error("CAS worker timed out")]
    CasTimeout,
    #[error("CAS worker failed")]
    CasFailure,
    #[error("CAS result failed independent validation")]
    CasInvalid,
    #[error("revision conflict")]
    Conflict,
    #[error("missing cell reference: {0}")]
    MissingReference(String),
    #[error("cyclic cell dependency")]
    DependencyCycle,
    #[error("unsupported project version")]
    Version,
    #[error("invalid project: {0}")]
    Invalid(String),
    #[error("parse error at token {0}")]
    Parse(usize),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("maximum root interval width must be a positive rational literal")]
    InvalidRootWidth,
    #[error("root isolation subdivision budget exceeded")]
    RootIsolationLimit,
    #[error("domain error: {0}")]
    Domain(String),
    #[error("resource limit exceeded")]
    Limit,
    #[error("project locked")]
    Locked,
    #[error("external change detected")]
    ExternalChange,
    #[error("history empty")]
    HistoryEmpty,
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::CasUnavailable => "cas_unavailable",
            Self::CasTimeout => "cas_timeout",
            Self::CasFailure => "cas_failure",
            Self::CasInvalid => "cas_invalid",
            Self::MissingReference(_) => "missing_reference",
            Self::DependencyCycle => "dependency_cycle",
            Self::Conflict => "revision_conflict",
            Self::Version => "unsupported_version",
            Self::RootIsolationLimit => "root_isolation_limit",
            Self::InvalidRootWidth => "invalid_root_width",
            Self::Invalid(_) => "invalid_project",
            Self::Parse(_) => "parse_error",
            Self::Unsupported(_) => "unsupported",
            Self::Domain(_) => "domain_error",
            Self::Limit => "resource_limit",
            Self::Locked => "project_locked",
            Self::ExternalChange => "external_change",
            Self::HistoryEmpty => "history_empty",
            Self::Io(_) => "io_error",
            Self::Json(_) => "invalid_json",
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "math.define")]
    Define {
        id: Option<u64>,
        name: String,
        source: String,
    },
    #[serde(rename = "math.define_latex")]
    DefineLatex {
        id: Option<u64>,
        name: String,
        source: String,
    },
    #[serde(rename = "math.define_handwritten")]
    DefineHandwritten {
        id: Option<u64>,
        name: String,
        source: String,
        ink: Option<model::CellInk>,
    },
    #[serde(rename = "math.assume")]
    Assume {
        symbol: String,
        assumption: Assumption,
    },
    #[serde(rename = "math.compact")]
    Compact {},
    #[serde(rename = "math.recalculate")]
    Recalculate { id: Option<u64> },
    #[serde(rename = "math.transform")]
    Transform {
        id: u64,
        operation: String,
        variable: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_width: Option<String>,
        #[serde(default)]
        bindings: BTreeMap<String, f64>,
    },
    #[serde(rename = "math.substitute")]
    Substitute {
        id: u64,
        values: BTreeMap<String, String>,
    },
    #[serde(rename = "math.select")]
    Select { id: u64 },
    #[serde(rename = "math.remove")]
    Remove { id: u64 },
    #[serde(rename = "math.note")]
    Note { id: u64, text: String },
    #[serde(rename = "math.branch")]
    Branch { name: String },
    #[serde(rename = "math.branch_research")]
    BranchResearch {
        branch: String,
        name: String,
        source: String,
        source_format: SourceFormat,
        assumptions: BTreeMap<String, Assumption>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        solve_for: Option<String>,
    },
    #[serde(rename = "math.checkout")]
    Checkout { name: String },
    #[serde(rename = "math.rename")]
    Rename { name: String },
    #[serde(rename = "math.undo")]
    Undo,
    #[serde(rename = "math.redo")]
    Redo,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: u64,
    pub actor: Actor,
    pub command: Command,
}
#[derive(Clone, Debug, Serialize)]
pub struct CellView {
    #[serde(flatten)]
    pub cell: Cell,
    pub has_ink: bool,
    pub expression: String,
    pub kind: String,
    pub mathml: String,
    pub definition_mathml: String,
    pub parameters: Vec<String>,
    pub dependent_symbol: Option<String>,
    pub result_text: Option<String>,
    pub result_mathml: Option<String>,
    pub symbols: Vec<String>,
    pub dimension: Option<[i32; 3]>,
    pub dependencies: Vec<u64>,
    pub dependents: Vec<u64>,
    pub resolved_expression: String,
    pub resolved_mathml: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub project_id: uuid::Uuid,
    pub name: String,
    pub revision: u64,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub active: String,
    pub branches: Vec<String>,
    pub selected: Option<u64>,
    pub cells: Vec<CellView>,
    pub assumptions: BTreeMap<String, Assumption>,
    pub history: Vec<Event>,
    pub node_count: usize,
    pub graph_stats: collection::GraphStats,
    pub engine: String,
    pub dependencies: Vec<dependencies::DependencyEdge>,
    pub calculation_order: Vec<u64>,
}
pub struct AppCore {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    saved: Vec<u8>,
}
impl AppCore {
    pub fn new(mut project: Project) -> Result<Self> {
        project.validate()?;
        project.graph.rebuild()?;
        // Recover legacy recipes only when the audit records their actual parameters.
        // Parameter-free operations can also be reconstructed from their output label.
        for (name, branch) in &mut project.branches {
            for cell in &mut branch.cells {
                if cell.calculation.is_some() {
                    continue;
                }
                let Some(output) = &cell.output else {
                    continue;
                };
                let recorded = project
                    .history
                    .iter()
                    .rev()
                    .filter(|event| event.branch == *name)
                    .filter_map(|event| {
                        serde_json::from_value::<Command>(event.command.clone()).ok()
                    })
                    .take_while(|command| !matches!(command, Command::Undo | Command::Redo))
                    .find_map(|command| match command {
                        Command::Transform {
                            id,
                            operation,
                            variable,
                            max_width,
                            bindings,
                        } if id == cell.id && operation == output.operation => Some(Calculation {
                            operation,
                            variable,
                            max_width,
                            bindings,
                            ..Default::default()
                        }),
                        Command::Substitute { id, values }
                            if id == cell.id && output.operation == "substitute" =>
                        {
                            Some(Calculation {
                                operation: "substitute".into(),
                                exact_bindings: values,
                                ..Default::default()
                            })
                        }
                        _ => None,
                    });
                cell.calculation = recorded.or_else(|| {
                    ["compute", "simplify", "determinant", "inverse", "transpose"]
                        .contains(&output.operation.as_str())
                        .then(|| Calculation {
                            operation: output.operation.clone(),
                            ..Default::default()
                        })
                });
            }
        }
        let active = project.active.clone();
        for branch in project.branches.keys().cloned().collect::<Vec<_>>() {
            project.active = branch;
            dependencies::resolve_current(&mut project)?;
        }
        project.active = active;
        project.validate()?;
        let saved = serde_json::to_vec(&project)?;
        Ok(Self {
            project,
            undo: vec![],
            redo: vec![],
            saved,
        })
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn mark_saved(&mut self) {
        self.saved = serde_json::to_vec(&self.project).expect("serializable project");
    }
    /// A recovered project has no saved baseline at its new location.
    pub fn mark_unsaved(&mut self) {
        self.saved.clear();
    }
    pub fn dirty(&self) -> bool {
        serde_json::to_vec(&self.project).is_ok_and(|b| b != self.saved)
    }
    pub fn snapshot(&self) -> Snapshot {
        let p = &self.project;
        let b = p.current();
        let dag =
            dependencies::DependencyGraph::build(&p.graph, b).expect("validated dependencies");
        Snapshot {
            project_id: p.id,
            name: p.name.clone(),
            revision: p.revision,
            dirty: self.dirty(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            active: p.active.clone(),
            branches: p.branches.keys().cloned().collect(),
            selected: b.selected,
            cells: b
                .cells
                .iter()
                .map(|c| CellView {
                    cell: Cell {
                        ink: None,
                        ..c.clone()
                    },
                    has_ink: c.ink.is_some(),
                    kind: structured::kind(&p.graph, c.resolved_root.unwrap_or(c.root)).into(),
                    expression: p.graph.text(c.root),
                    mathml: p.graph.mathml(c.root),
                    definition_mathml: p.graph.definition_mathml(c.root, &c.name),
                    parameters: p.graph.parameters(c.resolved_root.unwrap_or(c.root)),
                    dependent_symbol: p.graph.dependent_symbol(c.resolved_root.unwrap_or(c.root)),
                    result_text: c.output.as_ref().map(|o| {
                        o.root.map(|r| p.graph.text(r)).unwrap_or_else(|| {
                            o.value.map(|v| format!("{v:.12}")).unwrap_or_default()
                        })
                    }),
                    result_mathml: c.output.as_ref().and_then(|o| {
                        o.root.map(|r| {
                            if o.trust == Trust::Approximate && !p.graph.contains_approximate(r) {
                                p.graph.approximate_mathml(r)
                            } else {
                                p.graph.mathml(r)
                            }
                        })
                    }),
                    dependencies: dag.inputs[&c.id].clone(),
                    dependents: dag
                        .inputs
                        .iter()
                        .filter(|(_, deps)| deps.contains(&c.id))
                        .map(|(id, _)| *id)
                        .collect(),
                    resolved_expression: p.graph.text(c.resolved_root.unwrap_or(c.root)),
                    resolved_mathml: p.graph.mathml(c.resolved_root.unwrap_or(c.root)),
                    symbols: p
                        .graph
                        .symbols(c.resolved_root.unwrap_or(c.root))
                        .into_iter()
                        .collect(),
                    dimension: algebra::dimension(
                        &p.graph,
                        c.resolved_root.unwrap_or(c.root),
                        &b.assumptions,
                        0,
                    )
                    .ok()
                    .flatten(),
                })
                .collect(),
            assumptions: b.assumptions.clone(),
            history: p.history.iter().rev().take(32).cloned().collect(),
            node_count: p.graph.nodes.len(),
            graph_stats: collection::stats(p).expect("validated project graph"),
            engine: ENGINE.into(),
            dependencies: dag.edges(),
            calculation_order: dag.order,
        }
    }
    pub fn apply(&mut self, request: Request) -> Result<Snapshot> {
        if request.expected_revision != self.project.revision {
            return Err(Error::Conflict);
        }
        let mut next = self.project.clone();
        match &request.command {
            Command::Undo => {
                next = self.undo.last().cloned().ok_or(Error::HistoryEmpty)?;
            }
            Command::Redo => {
                next = self.redo.last().cloned().ok_or(Error::HistoryEmpty)?;
            }
            command => {
                if let Err(error) = execute(&mut next, command) {
                    if !matches!(error, Error::Limit) {
                        return Err(error);
                    }
                    // Discard partially built nodes, collect only the valid starting state, then retry once.
                    next = self.project.clone();
                    if collection::compact(&mut next)? == 0 {
                        return Err(error);
                    }
                    execute(&mut next, command)?;
                }
            }
        }
        next.revision = self.project.revision.checked_add(1).ok_or(Error::Limit)?;
        // Audit log records actual operations, including history navigation.
        next.history = self.project.history.clone();
        let audit_command = match &request.command {
            Command::DefineHandwritten {
                id, name, source, ..
            } => serde_json::json!({
                "method": "math.define_handwritten", "id": id, "name": name, "source": source
            }),
            command => serde_json::to_value(command)?,
        };
        next.history.push(Event {
            revision: next.revision,
            actor: request.actor,
            branch: next.active.clone(),
            command: audit_command,
            engine: ENGINE.into(),
        });
        if next.history.len() > 256 {
            next.history.remove(0);
        }
        if next.graph.nodes.len() >= 2048 && collection::stats(&next)?.unused >= 256 {
            collection::compact(&mut next)?;
        }
        next.validate()?;
        match request.command {
            Command::Undo => {
                self.undo.pop();
                self.redo.push(self.project.clone());
            }
            Command::Redo => {
                self.redo.pop();
                self.undo.push(self.project.clone());
            }
            _ => {
                self.undo.push(self.project.clone());
                self.redo.clear();
            }
        }
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
        self.project = next;
        Ok(self.snapshot())
    }
    pub fn preview_latex(&self, source: &str, id: Option<u64>) -> Result<latex::Preview> {
        let mut preview = self.project.clone();
        if preview.graph.nodes.len() >= 2048 && collection::stats(&preview)?.unused >= 256 {
            collection::compact(&mut preview)?;
        }
        let mut branch = preview.current().clone();
        let mut graph = preview.graph;
        let root = latex::parse(&mut graph, source)?;
        if let Some(id) = id {
            let cell = branch
                .cells
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or_else(|| Error::Invalid("cell".into()))?;
            cell.root = root;
        }
        dependencies::DependencyGraph::build(&graph, &branch)?;
        let resolved = dependencies::resolve(&mut graph, &branch, root)?;
        structured::shape(&graph, resolved)?;
        Ok(latex::Preview {
            parameters: graph.parameters(resolved),
            dependent_symbol: graph.dependent_symbol(resolved),
            expression: graph.text(root),
            mathml: graph.mathml(root),
            symbols: graph.symbols(resolved).into_iter().collect(),
            kind: structured::kind(&graph, resolved).into(),
        })
    }
    pub fn inspect(&self, id: u64) -> Result<serde_json::Value> {
        let cell = self
            .project
            .current()
            .cells
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| Error::Invalid("cell".into()))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut pending = vec![cell.root];
        pending.extend(cell.resolved_root);
        if let Some(root) = cell.output.as_ref().and_then(|o| o.root) {
            pending.push(root)
        }
        while let Some(i) = pending.pop() {
            if seen.insert(i) {
                pending.extend(self.project.graph.nodes[i].children())
            }
        }
        Ok(
            serde_json::json!({"cell":cell,"nodes":seen.into_iter().map(|i|serde_json::json!({"id":i,"node":self.project.graph.nodes[i],"children":self.project.graph.nodes[i].children()})).collect::<Vec<_>>(),"assumptions":self.project.current().assumptions,"engine":ENGINE,"revision":self.project.revision}),
        )
    }
}
fn execute(p: &mut Project, command: &Command) -> Result<()> {
    match command {
        Command::Compact {} => {
            collection::compact(p)?;
        }
        Command::Define { id, name, source } | Command::DefineLatex { id, name, source } => {
            let source_format = if matches!(command, Command::DefineLatex { .. }) {
                SourceFormat::Latex
            } else {
                SourceFormat::Expression
            };
            if !graph::valid_symbol(name) {
                return Err(Error::Invalid("name".into()));
            }
            let root = source_format.parse(&mut p.graph, source)?;
            if dependencies::references(&p.graph, root).is_empty() {
                structured::shape(&p.graph, root)?;
                algebra::dimension(&p.graph, root, &p.current().assumptions, 0)?;
            }
            if p.current()
                .cells
                .iter()
                .any(|c| c.name == *name && Some(c.id) != *id)
            {
                return Err(Error::Invalid("duplicate name".into()));
            }
            let mut changed_id = p.next_cell;
            if let Some(id) = id {
                changed_id = *id;
                let old = p
                    .current()
                    .cells
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or_else(|| Error::Invalid("cell".into()))?
                    .name
                    .clone();
                dependencies::rename_sources(p, &old, name)?;
                let c = p
                    .current_mut()
                    .cells
                    .iter_mut()
                    .find(|c| c.id == *id)
                    .ok_or_else(|| Error::Invalid("cell".into()))?;
                c.name = name.clone();
                c.source = source.clone();
                c.source_format = source_format;
                c.root = root;
                c.output = None;
            } else {
                let id = p.next_cell;
                p.next_cell = p.next_cell.checked_add(1).ok_or(Error::Limit)?;
                p.current_mut().cells.push(Cell {
                    id,
                    name: name.clone(),
                    source: source.clone(),
                    source_format,
                    root,
                    output: None,
                    calculation: Some(Calculation::default()),
                    calculation_error: None,
                    calculated_revision: None,
                    resolved_root: None,
                    ink: None,
                    note: String::new(),
                });
                p.current_mut().selected = Some(id);
            }
            dependencies::recalculate(p, std::collections::BTreeSet::from([changed_id]))?;
        }
        Command::DefineHandwritten {
            id,
            name,
            source,
            ink,
        } => {
            if let Some(ink) = ink {
                ink.validate()?;
            }
            let cell_id = id.unwrap_or(p.next_cell);
            execute(
                p,
                &Command::DefineLatex {
                    id: *id,
                    name: name.clone(),
                    source: source.clone(),
                },
            )?;
            let cell = p
                .current_mut()
                .cells
                .iter_mut()
                .find(|cell| cell.id == cell_id)
                .ok_or_else(|| Error::Invalid("cell".into()))?;
            cell.ink = ink.clone();
        }
        Command::Assume { symbol, assumption } => {
            if !graph::valid_symbol(symbol) {
                return Err(Error::Invalid("symbol".into()));
            }
            p.current_mut()
                .assumptions
                .insert(symbol.clone(), assumption.clone());
            let affected = dependencies::assumption_users(p, symbol);
            dependencies::recalculate(p, affected)?;
        }
        Command::Recalculate { id } => {
            let seeds = if let Some(id) = id {
                if !p.current().cells.iter().any(|c| c.id == *id) {
                    return Err(Error::Invalid("cell".into()));
                }
                std::collections::BTreeSet::from([*id])
            } else {
                p.current().cells.iter().map(|c| c.id).collect()
            };
            dependencies::recalculate(p, seeds)?;
        }
        Command::Transform {
            id,
            operation,
            variable,
            max_width,
            bindings,
        } => {
            let root_width = root_count::requested_width(operation, max_width.as_deref())?;
            if !graph::valid_symbol(variable) {
                return Err(Error::Invalid("variable".into()));
            }
            dependencies::resolve_current(p)?;
            let root = p
                .current()
                .cells
                .iter()
                .find(|c| c.id == *id)
                .ok_or_else(|| Error::Invalid("cell".into()))?
                .resolved_root
                .unwrap();
            structured::shape(&p.graph, root)?;
            algebra::dimension(&p.graph, root, &p.current().assumptions, 0)?;
            let assumptions = p.current().assumptions.clone();
            let plan = Calculation {
                operation: operation.clone(),
                variable: variable.clone(),
                bindings: bindings.clone(),
                max_width: max_width.clone(),
                ..Default::default()
            };
            let mut conditions = dependencies::assumption_conditions(p, root, &plan);
            let approximate = p.graph.contains_approximate(root);
            if approximate && !matches!(operation.as_str(), "compute" | "simplify" | "evaluate") {
                return Err(Error::Unsupported(
                    "exact operation on approximate input".into(),
                ));
            }
            let mut engine = ENGINE.to_string();
            let (result, value, trust, precision) = match operation.as_str() {
                "factor" => {
                    let (r, version) = cas::factor(&mut p.graph, root, variable)?;
                    engine = format!("{ENGINE}; sympy/{version}");
                    conditions.push(
                        "factorization over rationals; coefficient identity checked in Rust".into(),
                    );
                    (Some(r), None, Trust::Symbolic, "exact")
                }
                "count_real_roots" => {
                    let default = Assumption::default();
                    let count = root_count::count(
                        &mut p.graph,
                        root,
                        variable,
                        assumptions.get(variable).unwrap_or(&default),
                    )?;
                    conditions.push("distinct real roots counted by exact Sturm variations".into());
                    (Some(p.graph.number(count)?), None, Trust::Symbolic, "exact")
                }
                "isolate_real_roots" => {
                    let intervals = root_count::isolate(
                        &mut p.graph,
                        root,
                        variable,
                        assumptions.get(variable).unwrap_or(&Assumption::default()),
                        &root_width.unwrap_or_else(num_traits::One::one),
                    )?;
                    if let Some(width) = max_width {
                        conditions.push(format!("root interval width ≤ {width}"));
                    }
                    conditions.push("one distinct real root per isolating interval".into());
                    (Some(intervals), None, Trust::Symbolic, "exact")
                }
                "solve_polynomial" => {
                    let (r, version) = cas::solve(&mut p.graph, root, variable, &assumptions)?;
                    engine = format!("{ENGINE}; sympy/{version}");
                    conditions.push("real roots; rational factorization checked in Rust; linear/quadratic factors only; not a formal proof".into());
                    (Some(r), None, Trust::Symbolic, "exact")
                }
                "solve" => {
                    conditions.push("real roots; symbolic solver, not a formal proof".into());
                    (
                        Some(structured::solve(
                            &mut p.graph,
                            root,
                            variable,
                            &assumptions,
                        )?),
                        None,
                        Trust::Symbolic,
                        "exact",
                    )
                }
                "determinant" | "inverse" | "transpose" => {
                    let r = algebra::simplify(&mut p.graph, root, &assumptions)?;
                    (
                        Some(structured::matrix_call(
                            &mut p.graph,
                            if operation == "determinant" {
                                "det"
                            } else {
                                operation
                            },
                            r,
                            &assumptions,
                        )?),
                        None,
                        Trust::Symbolic,
                        "exact",
                    )
                }
                "compute" | "simplify" if approximate => (
                    Some(root),
                    None,
                    Trust::Approximate,
                    "authored decimal; no error bound",
                ),
                "compute" | "simplify" => (
                    Some(algebra::simplify(&mut p.graph, root, &assumptions)?),
                    None,
                    Trust::Symbolic,
                    "exact",
                ),
                "differentiate" => (
                    Some(algebra::differentiate(
                        &mut p.graph,
                        root,
                        variable,
                        &assumptions,
                    )?),
                    None,
                    Trust::Symbolic,
                    "exact",
                ),
                "integrate" => {
                    if !matches!(
                        p.graph.nodes[root],
                        graph::Node::Integral { lower: Some(_), .. }
                    ) {
                        conditions.push("antiderivative; add arbitrary constant C".into());
                    }
                    (
                        Some({
                            let integral =
                                if matches!(p.graph.nodes[root], graph::Node::Integral { .. }) {
                                    root
                                } else {
                                    p.graph.intern(graph::Node::Integral {
                                        body: root,
                                        variable: variable.clone(),
                                        lower: None,
                                        upper: None,
                                    })?
                                };
                            structured::shape(&p.graph, integral)?;
                            algebra::simplify(&mut p.graph, integral, &assumptions)?
                        }),
                        None,
                        Trust::Symbolic,
                        "exact",
                    )
                }
                "expand" => {
                    let poly = algebra::polynomial(&p.graph, root, variable, 0)?;
                    (
                        Some(algebra::from_polynomial(&mut p.graph, &poly, variable)?),
                        None,
                        Trust::Symbolic,
                        "exact",
                    )
                }
                "evaluate" => {
                    if bindings.len() > 64 || bindings.values().any(|v| !v.is_finite()) {
                        return Err(Error::Invalid("bindings".into()));
                    }
                    for (s, a) in &assumptions {
                        if let Some(v) = bindings.get(s)
                            && !a.accepts_real_sample(*v)
                        {
                            return Err(Error::Domain("binding violates assumption".into()));
                        }
                    }
                    conditions.extend(bindings.iter().map(|(s, v)| format!("{s} = {v}")));
                    let (result, value) =
                        structured::numeric(&mut p.graph, root, bindings, &assumptions)?;
                    (
                        result,
                        value,
                        Trust::Approximate,
                        "float64; no certified error bound",
                    )
                }
                _ => return Err(Error::Unsupported(operation.clone())),
            };
            if matches!(operation.as_str(), "compute" | "simplify" | "integrate")
                && structured::has_indefinite_integral(&p.graph, root)
                && !conditions
                    .iter()
                    .any(|s| s == "antiderivative; add arbitrary constant C")
            {
                conditions.push("antiderivative; add arbitrary constant C".into());
            }
            let output = Output {
                root: result,
                value,
                operation: operation.clone(),
                trust,
                precision: precision.into(),
                conditions,
                engine,
            };
            let revision = p.revision.checked_add(1).ok_or(Error::Limit)?;
            let c = p
                .current_mut()
                .cells
                .iter_mut()
                .find(|c| c.id == *id)
                .unwrap();
            c.output = Some(output);
            c.calculation_error = None;
            c.calculated_revision = Some(revision);
            c.calculation = Some(plan);
            p.current_mut().selected = Some(*id);
        }
        Command::Substitute { id, values } => {
            dependencies::resolve_current(p)?;
            let cell = p
                .current()
                .cells
                .iter()
                .find(|c| c.id == *id)
                .ok_or_else(|| Error::Invalid("cell".into()))?;
            let root = cell.resolved_root.unwrap_or(cell.root);
            structured::shape(&p.graph, root)?;
            algebra::dimension(&p.graph, root, &p.current().assumptions, 0)?;
            let assumptions = p.current().assumptions.clone();
            if p.graph.contains_approximate(root) {
                return Err(Error::Unsupported(
                    "exact substitution on approximate input".into(),
                ));
            }
            let result = substitution::apply(&mut p.graph, root, values, &assumptions)?;
            let plan = Calculation {
                operation: "substitute".into(),
                exact_bindings: values.clone(),
                ..Default::default()
            };
            let mut conditions = dependencies::assumption_conditions(p, root, &plan);
            conditions.extend(values.iter().map(|(s, v)| format!("{s} = {v}")));
            let revision = p.revision.checked_add(1).ok_or(Error::Limit)?;
            let cell = p
                .current_mut()
                .cells
                .iter_mut()
                .find(|c| c.id == *id)
                .unwrap();
            cell.output = Some(Output {
                root: Some(result),
                value: None,
                operation: "substitute".into(),
                trust: Trust::Symbolic,
                precision: "exact".into(),
                conditions,
                engine: ENGINE.into(),
            });
            cell.calculation = Some(plan);
            cell.calculated_revision = Some(revision);
            cell.calculation_error = None;
            p.current_mut().selected = Some(*id);
        }
        Command::Select { id } => {
            if !p.current().cells.iter().any(|c| c.id == *id) {
                return Err(Error::Invalid("cell".into()));
            }
            p.current_mut().selected = Some(*id)
        }
        Command::Remove { id } => {
            let b = p.current_mut();
            if !b.cells.iter().any(|c| c.id == *id) {
                return Err(Error::Invalid("cell".into()));
            }
            b.cells.retain(|c| c.id != *id);
            if b.selected == Some(*id) {
                b.selected = b.cells.first().map(|c| c.id)
            }
        }
        Command::Note { id, text } => {
            p.current_mut()
                .cells
                .iter_mut()
                .find(|c| c.id == *id)
                .ok_or_else(|| Error::Invalid("cell".into()))?
                .note = text.clone()
        }
        Command::Branch { name } => {
            if name.trim().is_empty() || name.len() > 64 || p.branches.contains_key(name) {
                return Err(Error::Invalid("branch name".into()));
            }
            let mut b = p.current().clone();
            b.parent = Some(p.active.clone());
            b.name = name.clone();
            p.branches.insert(name.clone(), b);
            p.active = name.clone();
        }
        Command::BranchResearch {
            branch,
            name,
            source,
            source_format,
            assumptions,
            solve_for,
        } => {
            if assumptions.is_empty()
                || assumptions.len() > 64
                || assumptions
                    .keys()
                    .any(|symbol| !graph::valid_symbol(symbol))
            {
                return Err(Error::Invalid("research assumptions".into()));
            }
            execute(
                p,
                &Command::Branch {
                    name: branch.clone(),
                },
            )?;
            p.current_mut().assumptions.extend(assumptions.clone());
            let affected = assumptions
                .keys()
                .flat_map(|symbol| dependencies::assumption_users(p, symbol))
                .collect();
            dependencies::recalculate(p, affected)?;
            let definition = match source_format {
                SourceFormat::Expression => Command::Define {
                    id: None,
                    name: name.clone(),
                    source: source.clone(),
                },
                SourceFormat::Latex => Command::DefineLatex {
                    id: None,
                    name: name.clone(),
                    source: source.clone(),
                },
            };
            execute(p, &definition)?;
            if let Some(variable) = solve_for {
                let id = p
                    .current()
                    .selected
                    .ok_or_else(|| Error::Invalid("research cell".into()))?;
                execute(
                    p,
                    &Command::Transform {
                        id,
                        operation: "solve".into(),
                        max_width: None,
                        variable: variable.clone(),
                        bindings: BTreeMap::new(),
                    },
                )?;
            }
        }
        Command::Checkout { name } => {
            if !p.branches.contains_key(name) {
                return Err(Error::Invalid("branch".into()));
            }
            p.active = name.clone()
        }
        Command::Rename { name } => p.name = name.clone(),
        Command::Undo | Command::Redo => unreachable!(),
    }
    Ok(())
}
