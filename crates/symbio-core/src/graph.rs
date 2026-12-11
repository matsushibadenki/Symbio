//! Immutable, structurally interned DAG. Node IDs are append-only between collections and revision-local.
use crate::{Error, Result};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
pub type Id = usize;
pub type Rational = BigRational;
pub const MAX_NODES: usize = 16000;
pub const MAX_SOLUTIONS: usize = 32;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum VectorOperand {
    Entries(Vec<Id>),
    Tensor(Id),
}

impl VectorOperand {
    pub(crate) fn children(&self) -> &[Id] {
        match self {
            Self::Entries(entries) => entries,
            Self::Tensor(id) => std::slice::from_ref(id),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(
    tag = "op",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Node {
    Number(String),
    Approximate {
        decimal: String,
        precision: Option<u32>,
    },
    Symbol(String),
    Reference(String),
    Add(Id, Id),
    Sub(Id, Id),
    Mul(Id, Id),
    Div(Id, Id),
    Pow(Id, Id),
    Call(String, Id),
    Apply(String, Vec<Id>),
    MatrixSelector([Id; 3]),
    VectorSelector(Id, Vec<Id>),
    VectorTensorSelector(Id, Id),
    VectorSize(Vec<Id>),
    VectorTensorSize(Id),
    ScalarProduct(Vec<Id>, Vec<Id>),
    TensorScalarProduct(VectorOperand, VectorOperand),
    VectorProduct(Vec<Id>, Vec<Id>),
    OuterProduct(Vec<Id>, Vec<Id>),
    MatrixTensor(Vec<Id>),
    ZeroMatrix(Id, Id),
    ConstantMatrix(Id, Id),
    ScalarMatrix(Id, Id),
    DiagonalMatrix(Vec<Id>),
    VectorTensor(Vec<Id>),
    Constant(String),
    Integral {
        body: Id,
        variable: String,
        lower: Option<Id>,
        upper: Option<Id>,
    },
    Derivative {
        body: Id,
        variable: String,
    },
    Aggregate {
        body: Id,
        variable: String,
        lower: Id,
        upper: Id,
        product: bool,
    },
    Matrix {
        rows: usize,
        cols: usize,
        entries: Vec<Id>,
    },
    Equation(Id, Id),
    /// Open isolating intervals in ascending order. Equal endpoints denote one exact root.
    RootIntervals(Vec<[Id; 2]>),
    Solutions {
        variable: String,
        values: Vec<Id>,
    },
}
impl Node {
    pub fn children(&self) -> Vec<Id> {
        match self {
            Self::Add(a, b)
            | Self::Sub(a, b)
            | Self::Mul(a, b)
            | Self::Div(a, b)
            | Self::Pow(a, b)
            | Self::ConstantMatrix(a, b)
            | Self::ScalarMatrix(a, b)
            | Self::VectorTensorSelector(a, b)
            | Self::ZeroMatrix(a, b)
            | Self::Equation(a, b) => vec![*a, *b],
            Self::Call(_, a) | Self::Derivative { body: a, .. } => vec![*a],
            Self::Integral {
                body, lower, upper, ..
            } => std::iter::once(*body)
                .chain(lower.iter().copied())
                .chain(upper.iter().copied())
                .collect(),
            Self::Aggregate {
                body, lower, upper, ..
            } => vec![*body, *lower, *upper],
            Self::ScalarProduct(left, right)
            | Self::VectorProduct(left, right)
            | Self::OuterProduct(left, right) => left.iter().chain(right).copied().collect(),
            Self::TensorScalarProduct(left, right) => left
                .children()
                .iter()
                .chain(right.children())
                .copied()
                .collect(),
            Self::VectorTensorSize(vector) => vec![*vector],
            Self::VectorSize(entries) => entries.clone(),
            Self::VectorSelector(index, entries) => std::iter::once(*index)
                .chain(entries.iter().copied())
                .collect(),
            Self::MatrixSelector(args) => args.to_vec(),
            Self::Apply(_, args) => args.clone(),
            Self::Matrix { entries, .. }
            | Self::DiagonalMatrix(entries)
            | Self::MatrixTensor(entries)
            | Self::VectorTensor(entries) => entries.clone(),
            Self::RootIntervals(bounds) => bounds.iter().flatten().copied().collect(),
            Self::Solutions { values, .. } => values.clone(),
            _ => vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub nodes: Vec<Node>,
    #[serde(skip)]
    index: HashMap<Node, Id>,
}
pub fn rational(s: &str) -> Result<Rational> {
    if s.len() > 4096 {
        return Err(Error::Limit);
    }
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let n = a
        .parse::<BigInt>()
        .map_err(|_| Error::Invalid("number".into()))?;
    let d = b
        .parse::<BigInt>()
        .map_err(|_| Error::Invalid("number".into()))?;
    if d.is_zero() {
        return Err(Error::Domain("division by zero".into()));
    }
    Ok(Rational::new(n, d))
}
pub fn rat_text(r: &Rational) -> String {
    if r.denom().is_one() {
        r.numer().to_string()
    } else {
        format!("{}/{}", r.numer(), r.denom())
    }
}
pub fn valid_symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_alphabetic() || c == '_' || (i > 0 && c.is_ascii_digit()))
}
impl Graph {
    pub fn rebuild(&mut self) -> Result<()> {
        if self.nodes.len() > MAX_NODES {
            return Err(Error::Limit);
        }
        self.index.clear();
        let mut depths = vec![];
        for (i, n) in self.nodes.iter().enumerate() {
            if n.children().iter().any(|c| *c >= i) {
                return Err(Error::Invalid("DAG reference".into()));
            }
            let d = 1 + n.children().iter().map(|c| depths[*c]).max().unwrap_or(0);
            if d > 96 {
                return Err(Error::Limit);
            }
            depths.push(d);
            match n {
                Node::Approximate { decimal, precision } => {
                    validate_approximate(decimal, *precision)?
                }
                Node::Number(s) => {
                    let r = rational(s)?;
                    if rat_text(&r) != *s {
                        return Err(Error::Invalid("canonical number".into()));
                    }
                }
                Node::Symbol(s) | Node::Reference(s) => {
                    if !valid_symbol(s) {
                        return Err(Error::Invalid("symbol".into()));
                    }
                }
                Node::ScalarProduct(left, right)
                | Node::VectorProduct(left, right)
                | Node::OuterProduct(left, right)
                    if left.len() > 32 || right.len() > 32 =>
                {
                    return Err(Error::Limit);
                }
                Node::TensorScalarProduct(left, right) => {
                    for operand in [left, right] {
                        match operand {
                            VectorOperand::Entries(entries) if entries.len() > 32 => {
                                return Err(Error::Limit);
                            }
                            VectorOperand::Tensor(id)
                                if !matches!(self.nodes.get(*id), Some(Node::VectorTensor(..))) =>
                            {
                                return Err(Error::Invalid("vector tensor operand".into()));
                            }
                            _ => {}
                        }
                    }
                }
                Node::MatrixTensor(args) | Node::VectorTensor(args)
                    if !(2..=32).contains(&args.len()) =>
                {
                    return Err(Error::Limit);
                }
                Node::VectorSize(entries) | Node::VectorSelector(_, entries)
                    if entries.len() > 32 =>
                {
                    return Err(Error::Limit);
                }
                Node::Apply(name, args) if !valid_symbol(name) || args.len() > 32 => {
                    return Err(Error::Invalid("function application".into()));
                }
                Node::Call(f, _)
                    if ![
                        "sin",
                        "dilog",
                        "cos",
                        "exp",
                        "log",
                        "sqrt",
                        "abs",
                        "det",
                        "identity",
                        "trace",
                        "rank",
                        "rowcount",
                        "columncount",
                        "transpose",
                        "inverse",
                        "floor",
                        "ceil",
                    ]
                    .contains(&f.as_str()) =>
                {
                    return Err(Error::Unsupported(f.clone()));
                }
                Node::Constant(s) if !["pi", "e"].contains(&s.as_str()) => {
                    return Err(Error::Invalid("constant".into()));
                }
                Node::Integral {
                    variable,
                    lower,
                    upper,
                    ..
                } => {
                    if !valid_symbol(variable) || lower.is_some() != upper.is_some() {
                        return Err(Error::Invalid("integral".into()));
                    }
                }
                Node::Derivative { variable, .. }
                | Node::Aggregate { variable, .. }
                | Node::Solutions { variable, .. }
                    if !valid_symbol(variable) =>
                {
                    return Err(Error::Invalid("bound variable".into()));
                }
                Node::Matrix {
                    rows,
                    cols,
                    entries,
                } if *rows == 0
                    || *cols == 0
                    || *rows > 8
                    || *cols > 8
                    || rows.checked_mul(*cols) != Some(entries.len()) =>
                {
                    return Err(Error::Invalid("matrix shape".into()));
                }
                Node::RootIntervals(bounds) => {
                    if bounds.len() > MAX_SOLUTIONS {
                        return Err(Error::Limit);
                    }
                    let mut previous = None;
                    for [a, b] in bounds {
                        let lo = self
                            .value(*a)
                            .ok_or_else(|| Error::Invalid("root interval endpoint".into()))?;
                        let hi = self
                            .value(*b)
                            .ok_or_else(|| Error::Invalid("root interval endpoint".into()))?;
                        if lo > hi
                            || previous.as_ref().is_some_and(|(end, point)| {
                                end > &lo || *point && lo == hi && end == &lo
                            })
                        {
                            return Err(Error::Invalid(
                                "root intervals must be ordered and disjoint".into(),
                            ));
                        }
                        previous = Some((hi, a == b));
                    }
                }
                Node::Solutions { values, .. } if values.len() > MAX_SOLUTIONS => {
                    return Err(Error::Limit);
                }
                _ => {}
            }
            if self.index.insert(n.clone(), i).is_some() {
                return Err(Error::Invalid("duplicate DAG node".into()));
            }
        }
        Ok(())
    }
    pub fn intern(&mut self, n: Node) -> Result<Id> {
        if let Some(id) = self.index.get(&n) {
            return Ok(*id);
        }
        if self.nodes.len() >= MAX_NODES {
            return Err(Error::Limit);
        }
        let id = self.nodes.len();
        self.nodes.push(n.clone());
        self.index.insert(n, id);
        Ok(id)
    }
    pub fn number(&mut self, n: i64) -> Result<Id> {
        self.intern(Node::Number(n.to_string()))
    }
    pub fn rat(&mut self, r: Rational) -> Result<Id> {
        let s = rat_text(&r);
        if s.len() > 4096 {
            return Err(Error::Limit);
        }
        self.intern(Node::Number(s))
    }
    pub fn value(&self, id: Id) -> Option<Rational> {
        match self.nodes.get(id)? {
            Node::Number(s) => rational(s).ok(),
            _ => None,
        }
    }
    /// Free symbols respect integral/sum binders. An indefinite integral's variable
    /// remains free in its antiderivative; a definite integral's variable does not.
    pub fn symbols(&self, id: Id) -> BTreeSet<String> {
        fn go(g: &Graph, id: Id, memo: &mut HashMap<Id, BTreeSet<String>>) -> BTreeSet<String> {
            if let Some(s) = memo.get(&id) {
                return s.clone();
            }
            let n = &g.nodes[id];
            let mut s = BTreeSet::new();
            match n {
                Node::Symbol(name) => {
                    s.insert(name.clone());
                }
                Node::Integral {
                    body,
                    variable,
                    lower: Some(l),
                    upper: Some(u),
                }
                | Node::Aggregate {
                    body,
                    variable,
                    lower: l,
                    upper: u,
                    ..
                } => {
                    s = go(g, *body, memo);
                    s.remove(variable);
                    s.extend(go(g, *l, memo));
                    s.extend(go(g, *u, memo));
                }
                Node::Integral {
                    body,
                    variable,
                    lower: None,
                    ..
                } => {
                    s = go(g, *body, memo);
                    s.insert(variable.clone());
                }
                _ => {
                    for child in n.children() {
                        s.extend(go(g, child, memo));
                    }
                }
            }
            memo.insert(id, s.clone());
            s
        }
        go(self, id, &mut HashMap::new())
    }
    pub fn text(&self, id: Id) -> String {
        self.format(id, false, 0).unwrap_or_else(|_| "…".into())
    }
    /// Presentation roles for an explicit equation z = f(x,y). Algebraic symbols
    /// remain unchanged; this only identifies the input controls for the model.
    pub fn dependent_symbol(&self, id: Id) -> Option<String> {
        if let Node::Equation(left, right) = self.nodes[id]
            && let Node::Symbol(ref name) = self.nodes[left]
            && !self.symbols(right).contains(name)
        {
            return Some(name.clone());
        }
        None
    }
    pub fn parameters(&self, id: Id) -> Vec<String> {
        let mut symbols = self.symbols(id);
        if let Some(name) = self.dependent_symbol(id) {
            symbols.remove(&name);
        }
        symbols.into_iter().collect()
    }
    pub fn definition_mathml(&self, id: Id, name: &str) -> String {
        if matches!(self.nodes[id], Node::Equation(..)) {
            return self.mathml(id);
        }
        let name = name
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let body = self
            .pretty_math(id, 0, 0)
            .unwrap_or_else(|_| "<mtext>…</mtext>".into());
        format!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><mrow><mi>{name}</mi><mo>:=</mo>{body}</mrow></math>"
        )
    }
    pub fn mathml(&self, id: Id) -> String {
        format!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">{}</math>",
            self.pretty_math(id, 0, 0)
                .unwrap_or_else(|_| "<mtext>…</mtext>".into())
        )
    }
    fn pretty_math(&self, id: Id, parent: u8, depth: usize) -> Result<String> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        let node = &self.nodes[id];
        let precedence = match node {
            Node::Equation(..) => 0,
            Node::Add(..) | Node::Sub(..) => 1,
            Node::Mul(..) | Node::Div(..) => 2,
            Node::Pow(..) => 3,
            _ => 4,
        };
        let f = |i, p| self.pretty_math(i, p, depth + 1);
        let text = match node {
            Node::Integral { .. }
            | Node::Derivative { .. }
            | Node::Aggregate { .. }
            | Node::Matrix { .. }
            | Node::Equation(..)
            | Node::Solutions { .. } => self.structured_math(id, depth)?,
            Node::RootIntervals(..) => self.format(id, true, depth)?,
            Node::Approximate { .. }
            | Node::Number(_)
            | Node::Symbol(_)
            | Node::Reference(_)
            | Node::Constant(_) => self.format(id, true, depth)?,
            Node::Add(a, b) => {
                let negative = match self.nodes[*a] {
                    Node::Sub(zero, body) if self.value(zero).is_some_and(|v| v.is_zero()) => {
                        Some(body)
                    }
                    Node::Mul(sign, body)
                        if self.value(sign) == Some(Rational::from_integer((-1).into())) =>
                    {
                        Some(body)
                    }
                    _ => None,
                };
                if let Some(body) = negative
                    && self.value(*b).is_some_and(|v| v > Rational::zero())
                {
                    format!("<mrow>{}<mo>−</mo>{}</mrow>", f(*b, 1)?, f(body, 2)?)
                } else {
                    format!("<mrow>{}<mo>+</mo>{}</mrow>", f(*a, 1)?, f(*b, 1)?)
                }
            }
            Node::Sub(a, b) => {
                if self.value(*a).is_some_and(|v| v.is_zero()) {
                    format!("<mrow><mo>−</mo>{}</mrow>", f(*b, 2)?)
                } else {
                    format!("<mrow>{}<mo>−</mo>{}</mrow>", f(*a, 1)?, f(*b, 2)?)
                }
            }
            Node::Mul(a, b) => {
                let op = if self.value(*a).is_some()
                    && matches!(self.nodes[*b], Node::Symbol(_) | Node::Pow(..))
                {
                    "<mo>&#x2062;</mo>"
                } else {
                    "<mo>·</mo>"
                };
                if self.value(*a) == Some(Rational::from_integer((-1).into())) {
                    format!("<mrow><mo>−</mo>{}</mrow>", f(*b, 2)?)
                } else {
                    format!("<mrow>{}{op}{}</mrow>", f(*a, 2)?, f(*b, 2)?)
                }
            }
            Node::Div(a, b) => format!("<mfrac>{}{}</mfrac>", f(*a, 0)?, f(*b, 0)?),
            Node::Pow(a, b) => {
                let mut base = f(*a, 4)?;
                if self.value(*a).is_some_and(|n| n < Rational::zero()) {
                    base = format!("<mrow><mo>(</mo>{base}<mo>)</mo></mrow>")
                }
                format!("<msup>{base}{}</msup>", f(*b, 0)?)
            }
            Node::ScalarProduct(..)
            | Node::VectorProduct(..)
            | Node::OuterProduct(..)
            | Node::DiagonalMatrix(..)
            | Node::ConstantMatrix(..)
            | Node::ScalarMatrix(..)
            | Node::ZeroMatrix(..)
            | Node::MatrixTensor(..)
            | Node::VectorTensor(..)
            | Node::TensorScalarProduct(..)
            | Node::VectorTensorSize(..)
            | Node::VectorSize(..)
            | Node::VectorTensorSelector(..)
            | Node::VectorSelector(..)
            | Node::MatrixSelector(..)
            | Node::Apply(..) => self.format(id, true, depth)?,
            Node::Call(name, a) => {
                let a = f(*a, 0)?;
                match name.as_str() {
                    "dilog" => dilog_math(&a),
                    "sqrt" => format!("<msqrt>{a}</msqrt>"),
                    "abs" => format!("<mrow><mo>|</mo>{a}<mo>|</mo></mrow>"),
                    "transpose" => format!("<msup>{a}<mi mathvariant=\"normal\">T</mi></msup>"),
                    "inverse" => format!("<msup>{a}<mrow><mo>−</mo><mn>1</mn></mrow></msup>"),
                    "floor" => format!("<mrow><mo>⌊</mo>{a}<mo>⌋</mo></mrow>"),
                    "ceil" => format!("<mrow><mo>⌈</mo>{a}<mo>⌉</mo></mrow>"),
                    _ => format!(
                        "<mrow><mi mathvariant=\"normal\">{name}</mi><mo>&#x2061;</mo><mo>(</mo>{a}<mo>)</mo></mrow>"
                    ),
                }
            }
        };
        if text.len() > 32768 {
            return Err(Error::Limit);
        }
        Ok(if precedence < parent && !matches!(node, Node::Div(..)) {
            format!("<mrow><mo>(</mo>{text}<mo>)</mo></mrow>")
        } else {
            text
        })
    }
    fn format(&self, id: Id, math: bool, depth: usize) -> Result<String> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        let f = |i| self.format(i, math, depth + 1);
        let result = match &self.nodes[id] {
            Node::Reference(s) => {
                if math {
                    format!("<mi class=\"cell-reference\" data-reference=\"{s}\">{s}</mi>")
                } else {
                    format!("@{s}")
                }
            }
            Node::Constant(s) => {
                if math {
                    format!(
                        "<mi mathvariant=\"normal\">{}</mi>",
                        if s == "pi" { "π" } else { "e" }
                    )
                } else {
                    s.clone()
                }
            }
            Node::Integral {
                body,
                variable,
                lower,
                upper,
            } => format!(
                "integral({}, {variable}, {}, {})",
                f(*body)?,
                lower.map(f).transpose()?.unwrap_or_default(),
                upper.map(f).transpose()?.unwrap_or_default()
            ),
            Node::Derivative { body, variable } => {
                format!("differentiate({}, {variable})", f(*body)?)
            }
            Node::Aggregate {
                body,
                variable,
                lower,
                upper,
                product,
            } => format!(
                "{}({}, {variable}, {}, {})",
                if *product { "product" } else { "sum" },
                f(*body)?,
                f(*lower)?,
                f(*upper)?
            ),
            Node::Matrix {
                rows,
                cols,
                entries,
            } => format!(
                "matrix({rows}x{cols}; {})",
                entries
                    .iter()
                    .map(|n| f(*n))
                    .collect::<Result<Vec<_>>>()?
                    .join(", ")
            ),
            Node::RootIntervals(bounds) => {
                if bounds.is_empty() {
                    if math {
                        "<mo>∅</mo>".into()
                    } else {
                        "∅".into()
                    }
                } else {
                    let mut parts = Vec::with_capacity(bounds.len());
                    for [a, b] in bounds {
                        let lo = f(*a)?;
                        let part = if a == b {
                            if math {
                                format!("<mrow><mo>{{</mo>{lo}<mo>}}</mo></mrow>")
                            } else {
                                format!("{{{lo}}}")
                            }
                        } else {
                            let hi = f(*b)?;
                            if math {
                                format!("<mrow><mo>(</mo>{lo}<mo>,</mo>{hi}<mo>)</mo></mrow>")
                            } else {
                                format!("({lo}, {hi})")
                            }
                        };
                        parts.push(part);
                    }
                    if math {
                        format!("<mrow>{}</mrow>", parts.join("<mo>∪</mo>"))
                    } else {
                        parts.join(" ∪ ")
                    }
                }
            }
            Node::Equation(a, b) => format!("{} = {}", f(*a)?, f(*b)?),
            Node::Solutions { variable, values } => format!(
                "{variable} in {{{}}}",
                values
                    .iter()
                    .map(|n| f(*n))
                    .collect::<Result<Vec<_>>>()?
                    .join(", ")
            ),

            Node::Approximate { decimal, .. } => {
                if math {
                    format!("<mrow><mo>≈</mo><mn>{decimal}</mn></mrow>")
                } else {
                    format!("≈{decimal}")
                }
            }
            Node::Number(n) => {
                if math {
                    if let Some((a, b)) = n.split_once('/') {
                        format!("<mfrac><mn>{a}</mn><mn>{b}</mn></mfrac>")
                    } else {
                        format!("<mn>{n}</mn>")
                    }
                } else {
                    n.clone()
                }
            }
            Node::TensorScalarProduct(left, right) => {
                let vector = |operand: &VectorOperand| -> Result<String> {
                    match operand {
                        VectorOperand::Tensor(id) => f(*id),
                        VectorOperand::Entries(entries) => {
                            let items = entries
                                .iter()
                                .map(|id| f(*id))
                                .collect::<Result<Vec<_>>>()?;
                            Ok(if math {
                                format!(
                                    "<mrow><mo>(</mo>{}<mo>)</mo></mrow>",
                                    items.join("<mo>,</mo>")
                                )
                            } else {
                                format!("[{}]", items.join(", "))
                            })
                        }
                    }
                };
                let (left, right) = (vector(left)?, vector(right)?);
                if math {
                    format!("<mrow>{left}<mo>·</mo>{right}</mrow>")
                } else {
                    format!("scalarproduct({left}, {right})")
                }
            }
            Node::ScalarProduct(left, right)
            | Node::VectorProduct(left, right)
            | Node::OuterProduct(left, right) => {
                let (name, operator) = match &self.nodes[id] {
                    Node::OuterProduct(..) => ("outerproduct", "⊗"),
                    Node::VectorProduct(..) => ("vectorproduct", "×"),
                    _ => ("scalarproduct", "·"),
                };
                let vector = |entries: &[Id]| -> Result<String> {
                    let entries = entries
                        .iter()
                        .map(|entry| f(*entry))
                        .collect::<Result<Vec<_>>>()?;
                    Ok(if math {
                        format!(
                            "<mrow><mo>(</mo>{}<mo>)</mo></mrow>",
                            entries.join("<mo>,</mo>")
                        )
                    } else {
                        format!("[{}]", entries.join(", "))
                    })
                };
                let (left, right) = (vector(left)?, vector(right)?);
                if math {
                    format!("<mrow>{left}<mo>{}</mo>{right}</mrow>", operator)
                } else {
                    format!("{}({left}, {right})", name)
                }
            }
            Node::DiagonalMatrix(entries) => {
                let entries = entries
                    .iter()
                    .map(|entry| f(*entry))
                    .collect::<Result<Vec<_>>>()?;
                if math {
                    format!(
                        "<mrow><mi>diag</mi><mo>(</mo>{}<mo>)</mo></mrow>",
                        entries.join("<mo>,</mo>")
                    )
                } else {
                    format!("diagonal({})", entries.join(", "))
                }
            }
            Node::ScalarMatrix(order, value) => {
                let (order, value) = (f(*order)?, f(*value)?);
                if math {
                    format!("<mrow>{value}<msub><mi>I</mi>{order}</msub></mrow>")
                } else {
                    format!("scalarmatrix({order}, {value})")
                }
            }
            Node::ConstantMatrix(order, value) => {
                let (order, value) = (f(*order)?, f(*value)?);
                if math {
                    format!(
                        "<mrow><mi>constant</mi><mo>(</mo>{order}<mo>,</mo>{value}<mo>)</mo></mrow>"
                    )
                } else {
                    format!("constantmatrix({order}, {value})")
                }
            }
            Node::ZeroMatrix(rows, cols) => {
                let (rows, cols) = (f(*rows)?, f(*cols)?);
                if math {
                    format!("<mrow><mi>zero</mi><mo>(</mo>{rows}<mo>,</mo>{cols}<mo>)</mo></mrow>")
                } else {
                    format!("zeromatrix({rows}, {cols})")
                }
            }
            Node::MatrixTensor(args) | Node::VectorTensor(args) => {
                let args = args.iter().map(|arg| f(*arg)).collect::<Result<Vec<_>>>()?;
                if math {
                    format!("<mrow>{}</mrow>", args.join("<mo>⊗</mo>"))
                } else {
                    format!(
                        "{}({})",
                        if matches!(&self.nodes[id], Node::VectorTensor(..)) {
                            "vectortensor"
                        } else {
                            "matrixtensor"
                        },
                        args.join(", ")
                    )
                }
            }
            Node::VectorTensorSize(vector) => {
                let vector = f(*vector)?;
                if math {
                    format!("<mrow><mi>size</mi><mo>(</mo>{vector}<mo>)</mo></mrow>")
                } else {
                    format!("vectorsize({vector})")
                }
            }
            Node::VectorSize(entries) => {
                let entries = entries
                    .iter()
                    .map(|entry| f(*entry))
                    .collect::<Result<Vec<_>>>()?;
                if math {
                    format!(
                        "<mrow><mi>size</mi><mo>(</mo><mo>[</mo>{}<mo>]</mo><mo>)</mo></mrow>",
                        entries.join("<mo>,</mo>")
                    )
                } else {
                    format!("vectorsize([{}])", entries.join(", "))
                }
            }
            Node::VectorTensorSelector(index, vector) => {
                let (index, vector) = (f(*index)?, f(*vector)?);
                if math {
                    format!("<mrow><mo>(</mo>{vector}<mo>)</mo><mo>[</mo>{index}<mo>]</mo></mrow>")
                } else {
                    format!("vectorselector({index}, {vector})")
                }
            }
            Node::VectorSelector(index, entries) => {
                let entries = entries
                    .iter()
                    .map(|entry| f(*entry))
                    .collect::<Result<Vec<_>>>()?;
                let index = f(*index)?;
                if math {
                    format!(
                        "<mrow><mo>(</mo>{}<mo>)</mo><mo>[</mo>{index}<mo>]</mo></mrow>",
                        entries.join("<mo>,</mo>")
                    )
                } else {
                    format!("vectorselector({index}, [{}])", entries.join(", "))
                }
            }
            Node::MatrixSelector([row, column, matrix]) => {
                let (row, column, matrix) = (f(*row)?, f(*column)?, f(*matrix)?);
                if math {
                    format!("<mrow>{matrix}<mo>[</mo>{row}<mo>,</mo>{column}<mo>]</mo></mrow>")
                } else {
                    format!("matrixselector({row}, {column}, {matrix})")
                }
            }
            Node::Apply(name, args) => {
                let arguments = args.iter().map(|arg| f(*arg)).collect::<Result<Vec<_>>>()?;
                if math {
                    format!(
                        "<mrow>{}<mo>(</mo>{}<mo>)</mo></mrow>",
                        symbol_math(name),
                        arguments.join("<mo>,</mo>")
                    )
                } else {
                    format!("{name}({})", arguments.join(", "))
                }
            }
            Node::Symbol(s) => {
                if math {
                    symbol_math(s)
                } else {
                    s.clone()
                }
            }
            Node::Call(name, a) => {
                let a = f(*a)?;
                if math {
                    match name.as_str() {
                        "dilog" => dilog_math(&a),
                        "sqrt" => format!("<msqrt>{a}</msqrt>"),
                        "abs" => format!("<mrow><mo>|</mo>{a}<mo>|</mo></mrow>"),
                        "transpose" => format!("<msup>{a}<mi mathvariant=\"normal\">T</mi></msup>"),
                        "inverse" => format!("<msup>{a}<mrow><mo>−</mo><mn>1</mn></mrow></msup>"),
                        "floor" => format!("<mrow><mo>⌊</mo>{a}<mo>⌋</mo></mrow>"),
                        "ceil" => format!("<mrow><mo>⌈</mo>{a}<mo>⌉</mo></mrow>"),
                        _ => format!(
                            "<mrow><mi mathvariant=\"normal\">{name}</mi><mo>&#x2061;</mo><mo>(</mo>{a}<mo>)</mo></mrow>"
                        ),
                    }
                } else {
                    format!("{name}({a})")
                }
            }
            n => {
                let cs = n.children();
                let a = f(cs[0])?;
                let b = f(cs[1])?;
                let op = match n {
                    Node::Add(..) => "+",
                    Node::Sub(..) => "−",
                    Node::Mul(..) => "·",
                    Node::Div(..) => "/",
                    _ => "^",
                };
                if math {
                    match n {
                        Node::Div(..) => format!("<mfrac>{a}{b}</mfrac>"),
                        Node::Pow(..) => {
                            format!("<msup><mrow><mo>(</mo>{a}<mo>)</mo></mrow>{b}</msup>")
                        }
                        _ => format!("<mrow><mo>(</mo>{a}<mo>{op}</mo>{b}<mo>)</mo></mrow>"),
                    }
                } else {
                    format!(
                        "({a} {} {b})",
                        match n {
                            Node::Sub(..) => "-",
                            Node::Mul(..) => "*",
                            _ => op,
                        }
                    )
                }
            }
        };
        if result.len() > 32768 {
            return Err(Error::Limit);
        }
        Ok(result)
    }
    pub fn approximate_mathml(&self, id: Id) -> String {
        fn go(g: &Graph, id: Id, depth: usize) -> Result<String> {
            if depth > 64 {
                return Err(Error::Limit);
            }
            let f = |id| go(g, id, depth + 1);
            Ok(match &g.nodes[id] {
                Node::Symbol(name) => symbol_math(name),
                Node::Matrix { cols, entries, .. } => {
                    let mut rows = String::new();
                    for row in entries.chunks(*cols) {
                        rows.push_str("<mtr>");
                        for e in row {
                            rows.push_str(&format!("<mtd>{}</mtd>", f(*e)?));
                        }
                        rows.push_str("</mtr>");
                    }
                    format!(
                        "<mrow><mo>[</mo><mtable columnspacing=\"1em\" rowspacing=\"0.45em\">{rows}</mtable><mo>]</mo></mrow>"
                    )
                }
                Node::Equation(a, b) => format!(
                    "<mrow>{}<mo>{}</mo>{}</mrow>",
                    f(*a)?,
                    if matches!(g.nodes[*a], Node::Symbol(_)) {
                        "≈"
                    } else {
                        "="
                    },
                    f(*b)?
                ),
                Node::Solutions { variable, values } => format!(
                    "<mrow>{}<mo>∈</mo><mo>{{</mo>{}<mo>}}</mo></mrow>",
                    symbol_math(variable),
                    values
                        .iter()
                        .map(|n| f(*n))
                        .collect::<Result<Vec<_>>>()?
                        .join("<mo>,</mo>")
                ),
                _ => {
                    let n = g.value(id).and_then(|v| v.to_f64()).ok_or(Error::Limit)?;
                    format!("<mn>{n}</mn>")
                }
            })
        }
        format!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">{}</math>",
            go(self, id, 0).unwrap_or_else(|_| "<mtext>…</mtext>".into())
        )
    }
    fn structured_math(&self, id: Id, depth: usize) -> Result<String> {
        let f = |i| self.pretty_math(i, 0, depth + 1);
        Ok(match &self.nodes[id] {
            Node::Integral {
                body,
                variable,
                lower,
                upper,
            } => {
                let sign = if let (Some(l), Some(u)) = (lower, upper) {
                    format!(
                        "<msubsup><mo largeop=\"true\">∫</mo>{}{}</msubsup>",
                        f(*l)?,
                        f(*u)?
                    )
                } else {
                    "<mo largeop=\"true\">∫</mo>".into()
                };
                format!(
                    "<mrow>{sign}<mrow>{}</mrow><mspace width=\"0.22em\"/><mi mathvariant=\"normal\">d</mi>{}</mrow>",
                    f(*body)?,
                    symbol_math(variable)
                )
            }
            Node::Derivative { body, variable } => format!(
                "<mrow><mfrac><mi mathvariant=\"normal\">d</mi><mrow><mi mathvariant=\"normal\">d</mi>{}</mrow></mfrac><mo>(</mo>{}<mo>)</mo></mrow>",
                symbol_math(variable),
                f(*body)?
            ),
            Node::Aggregate {
                body,
                variable,
                lower,
                upper,
                product,
            } => format!(
                "<mrow><munderover><mo largeop=\"true\">{}</mo><mrow>{}<mo>=</mo>{}</mrow>{}</munderover>{}</mrow>",
                if *product { "∏" } else { "∑" },
                symbol_math(variable),
                f(*lower)?,
                f(*upper)?,
                f(*body)?
            ),
            Node::Matrix { cols, entries, .. } => {
                let mut rows = String::new();
                for row in entries.chunks(*cols) {
                    rows.push_str("<mtr>");
                    for e in row {
                        rows.push_str(&format!("<mtd>{}</mtd>", f(*e)?));
                    }
                    rows.push_str("</mtr>");
                }
                format!(
                    "<mrow><mo stretchy=\"true\">[</mo><mtable columnspacing=\"1em\" rowspacing=\"0.45em\">{rows}</mtable><mo stretchy=\"true\">]</mo></mrow>"
                )
            }
            Node::Equation(a, b) => format!("<mrow>{}<mo>=</mo>{}</mrow>", f(*a)?, f(*b)?),
            Node::Solutions { variable, values } => {
                let body = values
                    .iter()
                    .map(|n| f(*n))
                    .collect::<Result<Vec<_>>>()?
                    .join("<mo>,</mo><mspace width=\"0.2em\"/>");
                if values.is_empty() {
                    format!("<mrow>{}<mo>∈</mo><mi>∅</mi></mrow>", symbol_math(variable))
                } else {
                    format!(
                        "<mrow>{}<mo>∈</mo><mo>{{</mo>{body}<mo>}}</mo></mrow>",
                        symbol_math(variable)
                    )
                }
            }
            _ => return Err(Error::Invalid("structured display".into())),
        })
    }
    pub(crate) fn contains_approximate(&self, root: Id) -> bool {
        let mut seen = BTreeSet::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if seen.insert(id) {
                let node = &self.nodes[id];
                if matches!(node, Node::Approximate { .. }) {
                    return true;
                }
                pending.extend(node.children());
            }
        }
        false
    }

    fn numeric_order(&self, id: Id) -> BTreeSet<Id> {
        let mut reachable = BTreeSet::new();
        let mut pending = vec![id];
        while let Some(i) = pending.pop() {
            if reachable.insert(i) {
                pending.extend(self.nodes[i].children());
            }
        }
        reachable
    }

    pub fn numeric(&self, id: Id, vars: &BTreeMap<String, f64>) -> Result<f64> {
        let mut values = HashMap::new();
        for i in self.numeric_order(id) {
            let value = self.nodes[i].scalar_value(vars, |child| values[&child])?;
            values.insert(i, value);
        }
        Ok(values[&id])
    }

    /// Prepare the reachable scalar operations once for repeated grid evaluations.
    pub fn numeric_sampler(&self, root: Id) -> Result<NumericSampler<'_>> {
        if root >= self.nodes.len() {
            return Err(Error::Invalid("root".into()));
        }
        let mut sampler = NumericSampler {
            root,
            operations: Vec::new(),
            divisor_factors: Vec::new(),
            values: vec![0.; root + 1],
        };
        let bindings = BTreeMap::new();
        for id in self.numeric_order(root) {
            let node = &self.nodes[id];
            if matches!(
                node,
                Node::Number(_) | Node::Constant(_) | Node::Approximate { .. }
            ) {
                sampler.values[id] = node.scalar_value(&bindings, |_| unreachable!())?;
            } else {
                sampler.operations.push((id, node));
            }
        }
        // Track zero-sensitive factors individually: a product or an even
        // power can retain its sign while one of its factors crosses zero.
        let mut pending = Vec::new();
        for &(_, node) in &sampler.operations {
            match *node {
                Node::Div(_, denominator) => pending.push(denominator),
                Node::Pow(base, exponent)
                    if matches!(
                        self.nodes[exponent],
                        Node::Number(_) | Node::Approximate { .. }
                    ) && sampler.values[exponent] < 0. =>
                {
                    pending.push(base)
                }
                _ => {}
            }
        }
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            match &self.nodes[id] {
                Node::Mul(a, b) => pending.extend([*a, *b]),
                Node::Pow(base, exp)
                    if matches!(self.nodes[*exp], Node::Number(_) | Node::Approximate { .. })
                        && sampler.values[*exp] > 0. =>
                {
                    pending.push(*base)
                }
                Node::Call(f, arg) if f == "abs" => pending.push(*arg),
                Node::Number(_) | Node::Constant(_) | Node::Approximate { .. } => {}
                _ => sampler.divisor_factors.push(id),
            }
        }
        Ok(sampler)
    }
}

pub struct NumericSampler<'a> {
    root: Id,
    operations: Vec<(Id, &'a Node)>,
    divisor_factors: Vec<Id>,
    values: Vec<f64>,
}

impl NumericSampler<'_> {
    /// SEG factors whose zeros exclude points from this sampled expression.
    pub fn divisor_factors(&self) -> &[Id] {
        &self.divisor_factors
    }

    pub fn divisor_sign_words(&self) -> usize {
        self.divisor_factors.len().div_ceil(64)
    }

    /// Record the side of each denominator zero from the same evaluation as
    /// the plotted height. Reuse the caller's storage across lattice points.
    pub fn evaluate_with_divisor_signs(
        &mut self,
        vars: &BTreeMap<String, f64>,
        signs: &mut [u64],
    ) -> Result<f64> {
        if signs.len() != self.divisor_sign_words() {
            return Err(Error::Invalid("divisor sign buffer".into()));
        }
        let height = self.evaluate(vars)?;
        for (word, factors) in signs.iter_mut().zip(self.divisor_factors.chunks(64)) {
            *word = factors.iter().enumerate().fold(0, |bits, (i, &id)| {
                bits | (u64::from(self.values[id].is_sign_negative()) << i)
            });
        }
        Ok(height)
    }

    pub fn evaluate(&mut self, vars: &BTreeMap<String, f64>) -> Result<f64> {
        for &(id, node) in &self.operations {
            self.values[id] = node.scalar_value(vars, |child| self.values[child])?;
        }
        Ok(self.values[self.root])
    }
}

impl Node {
    fn scalar_value(&self, vars: &BTreeMap<String, f64>, at: impl Fn(Id) -> f64) -> Result<f64> {
        let v = match self {
            Node::Approximate { decimal, .. } => {
                decimal.parse::<f64>().map_err(|_| Error::Limit)?
            }
            Node::Number(s) => rational(s)?.to_f64().ok_or(Error::Limit)?,
            Node::Constant(s) => {
                if s == "pi" {
                    std::f64::consts::PI
                } else {
                    std::f64::consts::E
                }
            }
            Node::Symbol(s) => *vars
                .get(s)
                .ok_or_else(|| Error::Domain(format!("missing {s}")))?,
            Node::Add(a, b) => at(*a) + at(*b),
            Node::Sub(a, b) => at(*a) - at(*b),
            Node::Mul(a, b) => at(*a) * at(*b),
            Node::Div(a, b) => at(*a) / at(*b),
            Node::Pow(a, b) => {
                if at(*a) == 0. && at(*b) <= 0. {
                    return Err(Error::Domain("undefined power".into()));
                }
                at(*a).powf(at(*b))
            }
            Node::Call(f, a) => match f.as_str() {
                "dilog" => crate::dilog::evaluate(at(*a))?,
                "sin" => at(*a).sin(),
                "cos" => at(*a).cos(),
                "exp" => at(*a).exp(),
                "log" => at(*a).ln(),
                "sqrt" => at(*a).sqrt(),
                "abs" => at(*a).abs(),
                "floor" => at(*a).floor(),
                "ceil" => at(*a).ceil(),
                _ => return Err(Error::Unsupported(f.clone())),
            },
            _ => {
                return Err(Error::Unsupported(
                    "reduce structured expression before numeric evaluation".into(),
                ));
            }
        };
        if !v.is_finite() {
            return Err(Error::Domain("non-finite result".into()));
        }
        Ok(v)
    }
}

fn dilog_math(argument: &str) -> String {
    format!(
        r#"<mrow><msub><mi mathvariant="normal">Li</mi><mn>2</mn></msub><mo>&#x2061;</mo><mo>(</mo>{argument}<mo>)</mo></mrow>"#
    )
}

pub fn symbol_math(s: &str) -> String {
    let glyph = match s {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "theta" => "θ",
        "lambda" => "λ",
        "mu" => "μ",
        "sigma" => "σ",
        "omega" => "ω",
        _ => s,
    };
    if let Some((a, b)) = s
        .split_once('_')
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
    {
        format!("<msub><mi>{a}</mi><mi>{b}</mi></msub>")
    } else {
        format!("<mi>{glyph}</mi>")
    }
}

pub(crate) fn validate_approximate(decimal: &str, precision: Option<u32>) -> Result<()> {
    if decimal.len() > 1024
        || !decimal
            .bytes()
            .all(|b| b.is_ascii_digit() || b".eE+-".contains(&b))
        || decimal.parse::<serde_json::Number>().is_err()
        || precision.is_some_and(|digits| !(1..=4096).contains(&digits))
    {
        return Err(Error::Invalid("approximate number".into()));
    }
    Ok(())
}
