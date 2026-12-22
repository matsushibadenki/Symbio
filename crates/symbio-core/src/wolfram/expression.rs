use super::syntax::{Item, Kind, arguments, group, unsupported};
use crate::{
    Error, Result,
    graph::{Graph, Id, Node, valid_symbol},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Bindings = BTreeMap<String, Option<(String, bool)>>;

pub(super) fn translate(items: &[Item<'_>], bindings: &Bindings) -> Result<(String, bool)> {
    let mut graph = Graph::default();
    let mut matrices = BTreeSet::new();
    let root = Parser {
        graph: &mut graph,
        bindings,
        matrices: &mut matrices,
        items,
    }
    .whole(0)?;
    Ok((
        crate::latex::source_from_graph(&graph, root)?,
        matrices.contains(&root),
    ))
}

pub(super) fn symbol(name: &str) -> bool {
    valid_symbol(name)
        && !name.contains('_')
        && !matches!(
            name,
            "E" | "Pi"
                | "I"
                | "Infinity"
                | "Indeterminate"
                | "Null"
                | "True"
                | "False"
                | "ComplexInfinity"
        )
}

struct Parser<'a, 's> {
    graph: &'a mut Graph,
    bindings: &'a Bindings,
    matrices: &'a mut BTreeSet<Id>,
    items: &'a [Item<'s>],
}

impl<'s> Parser<'_, 's> {
    fn whole(mut self, depth: usize) -> Result<Id> {
        let root = self.expr(0, depth)?;
        if !self.items.is_empty() {
            return Err(unsupported());
        }
        Ok(root)
    }

    fn nested(&mut self, items: &[Item<'_>], depth: usize) -> Result<Id> {
        Parser {
            graph: self.graph,
            bindings: self.bindings,
            matrices: self.matrices,
            items,
        }
        .whole(depth)
    }

    fn expr(&mut self, min: u8, depth: usize) -> Result<Id> {
        if depth > 48 {
            return Err(Error::Limit);
        }
        let (atom, tail) = self.items.split_first().ok_or_else(unsupported)?;
        self.items = tail;
        let mut left = match &atom.kind {
            Kind::Number => self.number(atom.raw)?,
            Kind::Word => {
                if let Some(args) = self.items.first().and_then(|item| group(item, '[')) {
                    self.items = &self.items[1..];
                    self.call(atom.raw, &arguments(args), depth + 1)?
                } else {
                    let mut matrix = false;
                    let node = match atom.raw {
                        "E" => Node::Constant("e".into()),
                        "Pi" | r"\[Pi]" => Node::Constant("pi".into()),
                        name if symbol(name) => match self.bindings.get(name) {
                            Some(Some((cell, is_matrix))) => {
                                matrix = *is_matrix;
                                Node::Reference(cell.clone())
                            }
                            Some(None) => return Err(unsupported()),
                            None => Node::Symbol(name.into()),
                        },
                        _ => return Err(unsupported()),
                    };
                    self.intern(node, matrix)?
                }
            }
            Kind::Group('(', items) => self.nested(items, depth + 1)?,
            Kind::Group('{', items) => self.matrix(items, depth + 1)?,
            Kind::Operator if matches!(atom.raw, "+" | "-" | r"\[Minus]" | "−") => {
                let right = self.expr(7, depth + 1)?;
                if atom.raw == "+" {
                    right
                } else {
                    let minus = self.graph.number(-1)?;
                    self.binary('*', minus, right)?
                }
            }
            _ => return Err(unsupported()),
        };

        while let Some(next) = self.items.first() {
            let implicit = matches!(next.kind, Kind::Number | Kind::Word | Kind::Group('(', _));
            let (precedence, op) = match next.raw {
                "==" | r"\[Equal]" | "⩵" => (1, '='),
                "+" => (3, '+'),
                "-" | r"\[Minus]" | "−" => (3, '-'),
                "*" | r"\[Times]" | r"\[InvisibleTimes]" | "×" | "\u{2062}" => (5, '*'),
                "/" => (5, '/'),
                "." => (6, '·'),
                "^" => (8, '^'),
                _ if implicit => (5, '*'),
                _ => break,
            };
            if precedence < min {
                break;
            }
            if !implicit {
                self.items = &self.items[1..];
            }
            let right = self.expr(precedence + u8::from(op != '^'), depth + 1)?;
            left = self.binary(op, left, right)?;
        }
        Ok(left)
    }

    fn intern(&mut self, node: Node, matrix: bool) -> Result<Id> {
        let id = self.graph.intern(node)?;
        if matrix {
            self.matrices.insert(id);
        }
        Ok(id)
    }

    fn binary(&mut self, op: char, left: Id, right: Id) -> Result<Id> {
        let a = self.matrices.contains(&left);
        let b = self.matrices.contains(&right);
        // Times and Power are listable in Wolfram Language. Symbio uses Mul and
        // Pow for different matrix operations, translated explicitly here.
        let matrix = match (op, a, b) {
            ('*', true, true)
            | ('^', true, _)
            | ('/', _, true)
            | ('+' | '-', true, false)
            | ('+' | '-', false, true)
            | ('·' | 'M', false, _)
            | ('·', _, false)
            | ('M', _, true)
            | ('^', _, true) => return Err(unsupported()),
            ('=', _, _) => false,
            _ => a || b,
        };
        let node = match op {
            '+' => Node::Add(left, right),
            '-' => Node::Sub(left, right),
            '*' | '·' => Node::Mul(left, right),
            '/' => Node::Div(left, right),
            '^' | 'M' => Node::Pow(left, right),
            '=' => Node::Equation(left, right),
            _ => return Err(unsupported()),
        };
        self.intern(node, matrix)
    }

    fn number(&mut self, raw: &str) -> Result<Id> {
        if raw.len() > 256 {
            return Err(Error::Limit);
        }
        if raw.bytes().all(|b| b.is_ascii_digit()) {
            return self.graph.rat(crate::graph::rational(raw)?);
        }
        let (mantissa, exponent) = raw
            .split_once("*^")
            .map_or((raw, None), |(m, e)| (m, Some(e)));
        let (digits, precision) = match mantissa.split_once('`') {
            Some((digits, "")) => (digits, None),
            Some((digits, p)) => (digits, Some(p.parse::<u32>().map_err(|_| unsupported())?)),
            None => (mantissa, None),
        };
        let mut decimal = digits.to_owned();
        if decimal.starts_with('.') {
            decimal.insert(0, '0');
        }
        if decimal.ends_with('.') {
            decimal.push('0');
        }
        if let Some(exp) = exponent {
            decimal.push('e');
            decimal.push_str(exp);
        }
        crate::graph::validate_approximate(&decimal, precision)?;
        self.graph.intern(Node::Approximate { decimal, precision })
    }

    fn matrix(&mut self, items: &[Item<'_>], depth: usize) -> Result<Id> {
        let rows = arguments(items);
        if !(1..=8).contains(&rows.len()) {
            return Err(unsupported());
        }
        let mut cols = 0;
        let mut entries = Vec::new();
        for row in &rows {
            let [row] = *row else {
                return Err(unsupported());
            };
            let row = arguments(group(row, '{').ok_or_else(unsupported)?);
            if !(1..=8).contains(&row.len()) || (cols != 0 && cols != row.len()) {
                return Err(unsupported());
            }
            cols = row.len();
            for entry in row {
                let entry = self.nested(entry, depth)?;
                if self.matrices.contains(&entry) {
                    return Err(unsupported());
                }
                entries.push(entry);
            }
        }
        self.intern(
            Node::Matrix {
                rows: rows.len(),
                cols,
                entries,
            },
            true,
        )
    }

    fn call(&mut self, head: &str, args: &[&[Item<'_>]], depth: usize) -> Result<Id> {
        if let [body, spec] = args
            && matches!(head, "D" | "Integrate" | "Sum" | "Product")
        {
            let arguments = match *spec {
                [item] if let Some(list) = group(item, '{') => {
                    let bounds = arguments(list);
                    if bounds.len() != 3 {
                        return Err(unsupported());
                    }
                    bounds
                }
                _ => vec![*spec],
            };
            let Some([variable]) = arguments.first().copied() else {
                return Err(unsupported());
            };
            let variable = variable.raw;
            if !symbol(variable) || self.bindings.contains_key(variable) {
                return Err(unsupported());
            }
            let body = self.nested(body, depth)?;
            if self.matrices.contains(&body) {
                return Err(unsupported());
            }
            let node = match (head, arguments.as_slice()) {
                ("D", [_]) => Node::Derivative {
                    body,
                    variable: variable.into(),
                },
                ("Integrate", [_]) => Node::Integral {
                    body,
                    variable: variable.into(),
                    lower: None,
                    upper: None,
                },
                (head @ ("Integrate" | "Sum" | "Product"), [_, lower, upper]) => {
                    let lower = self.nested(lower, depth)?;
                    let upper = self.nested(upper, depth)?;
                    if head == "Integrate" {
                        Node::Integral {
                            body,
                            variable: variable.into(),
                            lower: Some(lower),
                            upper: Some(upper),
                        }
                    } else {
                        Node::Aggregate {
                            body,
                            variable: variable.into(),
                            lower,
                            upper,
                            product: head == "Product",
                        }
                    }
                }
                _ => return Err(unsupported()),
            };
            return self.graph.intern(node);
        }
        match (head, args) {
            // Echo[expr] returns expr and displays a separate diagnostic cell.
            ("Echo", [arg]) => self.nested(arg, depth),
            ("Plus" | "Times", [first, second, rest @ ..]) if rest.len() <= 62 => {
                let op = if head == "Plus" { '+' } else { '*' };
                let left = self.nested(first, depth)?;
                let right = self.nested(second, depth)?;
                let mut result = self.binary(op, left, right)?;
                for arg in rest {
                    let right = self.nested(arg, depth)?;
                    result = self.binary(op, result, right)?;
                }
                Ok(result)
            }
            (
                "Power" | "Rational" | "Divide" | "Subtract" | "Equal" | "Dot" | "MatrixPower",
                [a, b],
            ) => {
                let left = self.nested(a, depth)?;
                let right = self.nested(b, depth)?;
                self.binary(
                    match head {
                        "Power" => '^',
                        "Dot" => '·',
                        "MatrixPower" => 'M',
                        "Subtract" => '-',
                        "Equal" => '=',
                        _ => '/',
                    },
                    left,
                    right,
                )
            }
            ("Log", [base, value]) => {
                let base = self.nested(base, depth)?;
                let value = self.nested(value, depth)?;
                if self.matrices.contains(&base) || self.matrices.contains(&value) {
                    return Err(unsupported());
                }
                let left = self.graph.intern(Node::Call("log".into(), value))?;
                let right = self.graph.intern(Node::Call("log".into(), base))?;
                self.binary('/', left, right)
            }
            (head, [arg]) => {
                let name = match head {
                    "Sin" => "sin",
                    "Cos" => "cos",
                    "Exp" => "exp",
                    "Sqrt" => "sqrt",
                    "Log" => "log",
                    "Abs" => "abs",
                    "Floor" => "floor",
                    "Ceiling" => "ceil",
                    "Det" => "det",
                    "Transpose" => "transpose",
                    "Inverse" => "inverse",
                    "IdentityMatrix" => "identity",
                    _ => return Err(unsupported()),
                };
                let arg = self.nested(arg, depth)?;
                let matrix = matches!(head, "Transpose" | "Inverse");
                if self.matrices.contains(&arg) != (matrix || head == "Det") {
                    return Err(unsupported());
                }
                self.intern(
                    Node::Call(name.into(), arg),
                    matrix || head == "IdentityMatrix",
                )
            }
            _ => Err(unsupported()),
        }
    }
}
