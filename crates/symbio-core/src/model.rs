use crate::{
    Error, RationalInterval, Result, algebra,
    graph::{Graph, Id, Rational, valid_symbol},
    parser,
};
use num_traits::Zero;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    #[default]
    Unspecified,
    Real,
    Nonnegative,
    Positive,
    Negative,
    Nonpositive,
    Interval(RationalInterval),
    Complex,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Assumption {
    pub domain: Domain,
    #[serde(default)]
    pub nonzero: bool,
    #[serde(default)]
    pub dimension: Option<[i32; 3]>,
}
impl Assumption {
    pub fn accepts_exact(&self, compare: impl Fn(&Rational) -> std::cmp::Ordering) -> bool {
        if let Domain::Interval(interval) = &self.domain {
            return interval.accepts(&compare)
                && (!self.nonzero || !compare(&Rational::zero()).is_eq());
        }
        self.accepts_sign(compare(&Rational::zero()))
    }

    fn accepts_sign(&self, sign: std::cmp::Ordering) -> bool {
        if self.nonzero && sign.is_eq() {
            return false;
        }
        match self.domain {
            Domain::Positive => sign.is_gt(),
            Domain::Negative => sign.is_lt(),
            Domain::Nonnegative => !sign.is_lt(),
            Domain::Nonpositive => !sign.is_gt(),
            Domain::Unspecified | Domain::Real | Domain::Complex | Domain::Interval(_) => true,
        }
    }

    pub fn accepts_real_sample(&self, value: f64) -> bool {
        value.is_finite()
            && match &self.domain {
                Domain::Interval(interval) => {
                    interval.accepts_sample(value) && (!self.nonzero || value != 0.)
                }
                _ => value
                    .partial_cmp(&0.0)
                    .is_some_and(|sign| self.accepts_sign(sign)),
            }
    }

    pub fn condition_text(&self, symbol: &str) -> String {
        let domain = match &self.domain {
            Domain::Interval(interval) => format!("∈ {interval}"),
            other => format!("{other:?}"),
        };
        format!(
            "{symbol}: {domain}{}",
            if self.nonzero { ", nonzero" } else { "" }
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    Symbolic,
    Approximate,
    Conjecture,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub root: Option<Id>,
    pub value: Option<f64>,
    pub operation: String,
    pub trust: Trust,
    pub precision: String,
    pub conditions: Vec<String>,
    pub engine: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFormat {
    #[default]
    Expression,
    Latex,
}
impl SourceFormat {
    pub fn parse(&self, graph: &mut Graph, source: &str) -> Result<Id> {
        match self {
            Self::Expression => parser::parse(graph, source),
            Self::Latex => crate::latex::parse(graph, source),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Calculation {
    pub operation: String,
    pub variable: String,
    #[serde(default)]
    pub bindings: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub exact_bindings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<String>,
}
impl Calculation {
    pub(crate) fn command(&self, id: u64) -> crate::Command {
        if self.operation == "substitute" {
            crate::Command::Substitute {
                id,
                values: self.exact_bindings.clone(),
            }
        } else {
            crate::Command::Transform {
                id,
                operation: self.operation.clone(),
                variable: self.variable.clone(),
                bindings: self.bindings.clone(),
                max_width: self.max_width.clone(),
            }
        }
    }
}
impl Default for Calculation {
    fn default() -> Self {
        Self {
            operation: "compute".into(),
            variable: "x".into(),
            bindings: BTreeMap::new(),
            exact_bindings: BTreeMap::new(),
            max_width: None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InkPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellInk {
    pub strokes: Vec<Vec<InkPoint>>,
}

impl CellInk {
    pub fn validate(&self) -> Result<usize> {
        let count = self.strokes.iter().map(Vec::len).sum();
        if self.strokes.is_empty()
            || self.strokes.len() > 256
            || count > 16384
            || self.strokes.iter().any(|stroke| {
                stroke.len() < 2
                    || stroke.iter().any(|point| {
                        !point.x.is_finite()
                            || !point.y.is_finite()
                            || !(0.0..=1000.1).contains(&point.x)
                            || !(0.0..=320.0).contains(&point.y)
                    })
            })
        {
            return Err(Error::Invalid("handwriting strokes".into()));
        }
        Ok(count)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: u64,
    pub name: String,
    pub source: String,
    #[serde(default)]
    pub source_format: SourceFormat,
    pub root: Id,
    pub output: Option<Output>,
    #[serde(default)]
    pub calculation: Option<Calculation>,
    #[serde(default)]
    pub calculation_error: Option<String>,
    #[serde(default)]
    pub calculated_revision: Option<u64>,
    #[serde(default)]
    pub resolved_root: Option<Id>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<CellInk>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Branch {
    pub name: String,
    pub parent: Option<String>,
    pub cells: Vec<Cell>,
    pub assumptions: BTreeMap<String, Assumption>,
    pub selected: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub actor: Actor,
    pub branch: String,
    pub command: serde_json::Value,
    pub engine: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    Human,
    Ai,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub schema_version: u32,
    pub id: uuid::Uuid,
    pub name: String,
    pub revision: u64,
    pub next_cell: u64,
    pub graph: Graph,
    pub branches: BTreeMap<String, Branch>,
    pub active: String,
    pub history: Vec<Event>,
}
impl Project {
    /// A research document without sample equations, assumptions or results.
    pub fn empty(name: &str) -> Result<Self> {
        let project = Self {
            schema_version: 1,
            id: uuid::Uuid::new_v4(),
            name: name.into(),
            revision: 0,
            next_cell: 1,
            graph: Graph::default(),
            active: "main".into(),
            history: vec![],
            branches: BTreeMap::from([(
                "main".into(),
                Branch {
                    name: "main".into(),
                    parent: None,
                    cells: vec![],
                    assumptions: BTreeMap::new(),
                    selected: None,
                },
            )]),
        };
        project.validate()?;
        Ok(project)
    }
    pub fn new(name: &str) -> Result<Self> {
        let mut graph = Graph::default();
        let root = parser::parse(&mut graph, "x^3 + 2*x^2 - 5*x")?;
        let second = parser::parse(&mut graph, "sqrt(x^2)")?;
        let assumptions = BTreeMap::from([(
            "x".into(),
            Assumption {
                domain: Domain::Real,
                ..Default::default()
            },
        )]);
        let derivative = algebra::differentiate(&mut graph, root, "x", &assumptions)?;
        let simplified = algebra::simplify(&mut graph, second, &assumptions)?;
        let output = |root, operation: &str| {
            Some(Output {
                root: Some(root),
                value: None,
                operation: operation.into(),
                trust: Trust::Symbolic,
                precision: "exact".into(),
                conditions: vec!["x: real".into()],
                engine: crate::ENGINE.into(),
            })
        };
        let cells = vec![
            Cell {
                source_format: SourceFormat::Expression,
                id: 1,
                name: "f".into(),
                source: "x^3 + 2*x^2 - 5*x".into(),
                root,
                output: output(derivative, "differentiate"),
                calculation: Some(Calculation {
                    operation: "differentiate".into(),
                    ..Default::default()
                }),
                calculation_error: None,
                calculated_revision: None,
                resolved_root: None,
                ink: None,
                note: String::new(),
            },
            Cell {
                source_format: SourceFormat::Expression,
                id: 2,
                name: "g".into(),
                source: "sqrt(x^2)".into(),
                root: second,
                output: output(simplified, "simplify"),
                calculation: Some(Calculation {
                    operation: "simplify".into(),
                    ..Default::default()
                }),
                calculation_error: None,
                calculated_revision: None,
                resolved_root: None,
                ink: None,
                note: String::new(),
            },
        ];
        let branch = Branch {
            name: "main".into(),
            parent: None,
            cells,
            assumptions,
            selected: Some(1),
        };
        let project = Self {
            schema_version: 1,
            id: uuid::Uuid::new_v4(),
            name: name.into(),
            revision: 0,
            next_cell: 3,
            graph,
            branches: BTreeMap::from([("main".into(), branch)]),
            active: "main".into(),
            history: vec![],
        };
        project.validate()?;
        Ok(project)
    }
    pub fn current(&self) -> &Branch {
        &self.branches[&self.active]
    }
    pub fn current_mut(&mut self) -> &mut Branch {
        self.branches
            .get_mut(&self.active)
            .expect("validated branch")
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err(Error::Version);
        }
        if self.name.trim().is_empty()
            || self.name.len() > 120
            || self.branches.is_empty()
            || self.branches.len() > 16
            || !self.branches.contains_key(&self.active)
            || self.history.len() > 256
        {
            return Err(Error::Invalid("document".into()));
        }
        let mut graph = self.graph.clone();
        graph.rebuild()?;
        let mut ink_points = 0;
        for (name, b) in &self.branches {
            if name != &b.name
                || name.is_empty()
                || name.len() > 64
                || b.cells.len() > 128
                || b.assumptions.len() > 64
            {
                return Err(Error::Limit);
            }
            let mut seen = BTreeSet::new();
            let mut names = BTreeSet::new();
            crate::dependencies::DependencyGraph::build(&graph, b)?;
            for c in &b.cells {
                if let Some(ink) = &c.ink {
                    ink_points += ink.validate()?;
                    if ink_points > 64000 {
                        return Err(Error::Limit);
                    }
                }
                if c.id >= self.next_cell
                    || !seen.insert(c.id)
                    || !names.insert(c.name.clone())
                    || !valid_symbol(&c.name)
                    || c.source.len() > 2048
                    || c.note.len() > 4096
                    || c.root >= graph.nodes.len()
                {
                    return Err(Error::Invalid("cell".into()));
                }
                if crate::dependencies::references(&graph, c.root).is_empty() {
                    crate::structured::shape(&graph, c.root)?;
                }
                if c.source_format.parse(&mut graph, &c.source)? != c.root {
                    return Err(Error::Invalid("source/root mismatch".into()));
                }
                if c.calculation_error.is_none()
                    && crate::dependencies::references(&graph, c.root).is_empty()
                {
                    algebra::dimension(&graph, c.root, &b.assumptions, 0)?;
                }
                if c.calculation_error.is_some() && c.output.is_some() {
                    return Err(Error::Invalid("failed calculation has output".into()));
                }
                if let Some(plan) = &c.calculation {
                    crate::dependencies::validate_plan(plan)?;
                }
                if let Some(root) = c.resolved_root {
                    if root >= self.graph.nodes.len() {
                        return Err(Error::Invalid("resolved root".into()));
                    }
                    let expected = crate::dependencies::resolve(&mut graph, b, c.root)?;
                    if root != expected {
                        return Err(Error::Invalid("resolved source mismatch".into()));
                    }
                    if c.calculation_error.is_none() {
                        crate::structured::shape(&graph, root)?;
                        algebra::dimension(&graph, root, &b.assumptions, 0)?;
                    }
                }
                if let Some(o) = &c.output
                    && (o.root.is_some_and(|r| r >= self.graph.nodes.len())
                        || o.value.is_some_and(|v| !v.is_finite())
                        || o.conditions.len() > 128
                        || o.conditions.iter().any(|s| s.len() > 256))
                {
                    return Err(Error::Invalid("output".into()));
                }
                if let Some(r) = c.output.as_ref().and_then(|o| o.root) {
                    crate::structured::shape(&graph, r)?;
                }
            }
            if b.selected.is_some_and(|id| !seen.contains(&id)) {
                return Err(Error::Invalid("selection".into()));
            }
            for (s, a) in &b.assumptions {
                if !valid_symbol(s)
                    || a.dimension
                        .is_some_and(|d| d.iter().any(|v| v.unsigned_abs() > 16))
                {
                    return Err(Error::Invalid("assumption".into()));
                }
            }
        }
        Ok(())
    }
}
