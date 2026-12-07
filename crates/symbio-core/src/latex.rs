//! Bounded mathematical LaTeX, not a TeX interpreter. No macros, HTML or file I/O.
//! All accepted notation constructs the same immutable SEG as the expression parser.
use crate::{
    Error, Result,
    graph::{Graph, Id, Node, Rational, VectorOperand},
    parser,
};
use serde::Serialize;

// Generated LaTeX retains the grouping of products imported from MathJSON
// and OpenMath. Parser calls count more than one level per nested group.
const MAX_PARSE_DEPTH: usize = 104;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(String),
    Approximate(String, Option<u32>),
    Symbol(String),
    Reference(String),
    Apply(String),
    Command(String),
    Op(char),
    Row,
    End,
}

#[derive(Serialize)]
pub struct Preview {
    pub expression: String,
    pub mathml: String,
    pub symbols: Vec<String>,
    pub kind: String,
    pub parameters: Vec<String>,
    pub dependent_symbol: Option<String>,
}
pub fn preview(source: &str) -> Result<Preview> {
    let mut graph = Graph::default();
    let root = parse(&mut graph, source)?;
    if crate::dependencies::references(&graph, root).is_empty() {
        crate::structured::shape(&graph, root)?;
    }
    Ok(Preview {
        parameters: graph.parameters(root),
        dependent_symbol: graph.dependent_symbol(root),
        kind: crate::structured::kind(&graph, root).into(),
        expression: graph.text(root),
        mathml: graph.mathml(root),
        symbols: graph.symbols(root).into_iter().collect(),
    })
}

pub fn parse(graph: &mut Graph, source: &str) -> Result<Id> {
    if source.len() > 2048 {
        return Err(Error::Limit);
    }
    let mut source = source.trim();
    for (open, close) in [("$$", "$$"), ("$", "$"), (r"\(", r"\)"), (r"\[", r"\]")] {
        if source.starts_with(open) {
            if source.len() < open.len() + close.len() || !source.ends_with(close) {
                return Err(Error::Parse(0));
            }
            source = &source[open.len()..source.len() - close.len()];
            break;
        }
    }
    let chars: Vec<_> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        let token = match c {
            c if c.is_whitespace() => continue,
            '\\' => {
                if i >= chars.len() {
                    return Err(Error::Parse(i));
                }
                if chars[i] == '\\' {
                    i += 1;
                    tokens.push(Token::Row);
                    continue;
                }
                if ['{', '}'].contains(&chars[i]) {
                    tokens.push(Token::Op(chars[i]));
                    i += 1;
                    continue;
                }
                if [',', ';', ':', '!', ' '].contains(&chars[i]) {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if start == i {
                    return Err(Error::Parse(i));
                }
                let name: String = chars[start..i].iter().collect();
                match name.as_str() {
                    "quad" | "qquad" | "displaystyle" => continue,
                    "symbioapprox" => {
                        if chars.get(i) != Some(&'{') {
                            return Err(Error::Parse(i));
                        }
                        i += 1;
                        let start = i;
                        while i < chars.len() && chars[i] != '}' {
                            i += 1;
                        }
                        if chars.get(i) != Some(&'}') {
                            return Err(Error::Parse(i));
                        }
                        let literal: String = chars[start..i].iter().collect();
                        i += 1;
                        let (decimal, precision) =
                            if let Some((decimal, digits)) = literal.split_once(':') {
                                (decimal, Some(digits.parse().map_err(|_| Error::Parse(i))?))
                            } else {
                                (literal.as_str(), None)
                            };
                        crate::graph::validate_approximate(decimal, precision)?;
                        Token::Approximate(decimal.into(), precision)
                    }
                    "cell" => {
                        if chars.get(i) != Some(&'{') {
                            return Err(Error::Parse(i));
                        }
                        i += 1;
                        let start = i;
                        while i < chars.len() && chars[i] != '}' {
                            i += 1;
                        }
                        let name: String = chars[start..i].iter().collect();
                        if chars.get(i) != Some(&'}') || !crate::graph::valid_symbol(&name) {
                            return Err(Error::Parse(i));
                        }
                        i += 1;
                        Token::Reference(name)
                    }
                    "mathit" | "symbioapply" => {
                        let name_command = name == "symbioapply";
                        if chars.get(i) != Some(&'{') {
                            return Err(Error::Parse(i));
                        }
                        i += 1;
                        let start = i;
                        while i < chars.len() && chars[i] != '}' {
                            i += 1;
                        }
                        let name: String = chars[start..i].iter().collect();
                        if chars.get(i) != Some(&'}') || !crate::graph::valid_symbol(&name) {
                            return Err(Error::Parse(i));
                        }
                        i += 1;
                        if name_command {
                            Token::Apply(name)
                        } else {
                            Token::Symbol(name)
                        }
                    }
                    "operatorname" | "mathrm"
                        if chars.get(i..i + 4) == Some(&['{', 'L', 'i', '}']) =>
                    {
                        i += 4;
                        Token::Command("dilog".into())
                    }
                    "mathrm" => {
                        if chars.get(i..i + 3) == Some(&['{', 'd', '}']) {
                            i += 3;
                            Token::Symbol("d".into())
                        } else {
                            return Err(Error::Unsupported(
                                "LaTeX \\mathrm: differential d only".into(),
                            ));
                        }
                    }
                    "partial" => Token::Symbol("d".into()),
                    "pi" => Token::Command("pi".into()),
                    "top" => Token::Symbol("T".into()),
                    "int" | "sum" | "prod" | "begin" | "end" | "identity" | "trace" | "rank"
                    | "rowcount" | "columncount" | "det" | "lfloor" | "rfloor" | "lceil"
                    | "rceil" => Token::Command(name),
                    "cdot" | "times" => Token::Op('*'),
                    "div" => Token::Op('/'),
                    "scalarmatrix"
                    | "diagonalmatrix"
                    | "constantmatrix"
                    | "zeromatrix"
                    | "vectortensor"
                    | "matrixtensor"
                    | "outerproduct"
                    | "vectorproduct"
                    | "scalarproduct"
                    | "vectorsize"
                    | "vectortensorsize"
                    | "vectortensorselector"
                    | "vectorselector"
                    | "matrixselector"
                    | "frac"
                    | "dfrac"
                    | "tfrac"
                    | "sqrt"
                    | "sin"
                    | "cos"
                    | "exp"
                    | "ln"
                    | "log"
                    | "left"
                    | "right"
                    | "lvert"
                    | "rvert" => Token::Command(name),
                    // Greek letters are variables, never implicit physical or numeric constants.
                    "alpha" | "beta" | "gamma" | "delta" | "theta" | "lambda" | "mu" | "sigma"
                    | "omega" => Token::Symbol(name),
                    _ => return Err(Error::Unsupported(format!("LaTeX \\{name}"))),
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i - 1;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                Token::Number(chars[start..i].iter().collect())
            }
            c if c.is_ascii_alphabetic() => Token::Symbol(c.to_string()),
            c if "+-*/^(){}[]|_=&,".contains(c) => Token::Op(c),
            '−' => Token::Op('-'),
            '×' | '·' => Token::Op('*'),
            _ => return Err(Error::Parse(i - 1)),
        };
        tokens.push(token);
        if tokens.len() > 512 {
            return Err(Error::Limit);
        }
    }
    if tokens.len() > 512 {
        return Err(Error::Limit);
    }
    tokens.push(Token::End);
    let mut p = Parser {
        graph,
        tokens,
        pos: 0,
        level: 0,
        integral_stops: Vec::new(),
    };
    let root = p.expression(0, 0)?;
    if p.peek() != &Token::End {
        return Err(Error::Parse(p.pos));
    }
    Ok(root)
}
struct Parser<'a> {
    graph: &'a mut Graph,
    tokens: Vec<Token>,
    pos: usize,
    level: usize,
    integral_stops: Vec<usize>,
}
impl Parser<'_> {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::End)
    }
    fn take(&mut self) -> Token {
        let t = self.peek().clone();
        self.pos += 1;
        t
    }
    fn expect(&mut self, expected: Token) -> Result<()> {
        if self.peek() != &expected {
            return Err(Error::Parse(self.pos));
        }
        self.pos += 1;
        Ok(())
    }
    fn group(&mut self, depth: usize) -> Result<Id> {
        self.expect(Token::Op('{'))?;
        self.level += 1;
        let root = self.expression(0, depth + 1)?;
        self.level -= 1;
        self.expect(Token::Op('}'))?;
        Ok(root)
    }
    fn arguments(&mut self, depth: usize) -> Result<Vec<Id>> {
        self.expect(Token::Op('{'))?;
        self.level += 1;
        let mut args = Vec::new();
        if self.peek() != &Token::Op('}') {
            loop {
                if args.len() == 32 {
                    return Err(Error::Limit);
                }
                args.push(self.expression(0, depth + 1)?);
                if self.peek() != &Token::Op(',') {
                    break;
                }
                self.take();
            }
        }
        self.expect(Token::Op('}'))?;
        self.level -= 1;
        Ok(args)
    }
    fn exponent(&mut self, depth: usize) -> Result<Id> {
        if self.peek() == &Token::Op('{') {
            return self.group(depth);
        }
        // TeX's unbraced exponent is one token: refuse ambiguous multi-digit input.
        match self.peek() {
            Token::Number(s) if s.len() == 1 => {}
            Token::Symbol(_) => {}
            _ => return Err(Error::Unsupported("LaTeX exponent: use ^{...}".into())),
        }
        self.atom(depth + 1)
    }
    fn atom(&mut self, depth: usize) -> Result<Id> {
        if depth > MAX_PARSE_DEPTH {
            return Err(Error::Limit);
        }
        match self.take() {
            Token::Approximate(decimal, precision) => {
                self.graph.intern(Node::Approximate { decimal, precision })
            }
            Token::Apply(name) => {
                let args = self.arguments(depth)?;
                self.graph.intern(Node::Apply(name, args))
            }
            Token::Number(s) => parser::parse(self.graph, &s),
            Token::Reference(s) => self.graph.intern(Node::Reference(s)),
            Token::Symbol(mut s) => {
                if self.peek() == &Token::Op('_') {
                    self.take();
                    let grouped = self.peek() == &Token::Op('{');
                    if grouped {
                        self.take();
                    }
                    let index = match self.take() {
                        Token::Symbol(v) | Token::Number(v)
                            if v.chars().all(|c| c.is_ascii_alphanumeric()) =>
                        {
                            v
                        }
                        _ => return Err(Error::Parse(self.pos)),
                    };
                    if grouped {
                        self.expect(Token::Op('}'))?;
                    }
                    s = format!("{s}_{index}");
                }
                if !crate::graph::valid_symbol(&s) {
                    return Err(Error::Parse(self.pos));
                }
                self.graph.intern(Node::Symbol(s))
            }
            Token::Op(open @ ('(' | '{' | '[')) => {
                self.level += 1;
                let a = self.expression(0, depth + 1)?;
                self.level -= 1;
                self.expect(Token::Op(match open {
                    '(' => ')',
                    '{' => '}',
                    _ => ']',
                }))?;
                Ok(a)
            }
            Token::Op('-') => {
                let b = self.expression(5, depth + 1)?;
                if let Some(value) = self.graph.value(b) {
                    return self.graph.rat(-value);
                }
                let a = self.graph.number(-1)?;
                self.graph.intern(Node::Mul(a, b))
            }
            Token::Op('+') => self.expression(5, depth + 1),
            Token::Command(s) => match s.as_str() {
                "pi" => self.graph.intern(Node::Constant("pi".into())),
                "int" => self.integral(depth),
                "sum" | "prod" => self.aggregate(depth, s == "prod"),
                "begin" => self.matrix(depth),
                "lfloor" | "lceil" => {
                    let a = self.expression(0, depth + 1)?;
                    self.expect(Token::Command(
                        if s == "lfloor" { "rfloor" } else { "rceil" }.into(),
                    ))?;
                    self.graph.intern(Node::Call(
                        if s == "lfloor" { "floor" } else { "ceil" }.into(),
                        a,
                    ))
                }
                "frac" | "dfrac" | "tfrac" => {
                    if self.tokens.get(self.pos..self.pos+7).is_some_and(|t| matches!(t, [Token::Op('{'),Token::Symbol(d),Token::Op('}'),Token::Op('{'),Token::Symbol(dd),Token::Symbol(_),Token::Op('}')] if d=="d"&&dd=="d")) {
                        let Token::Symbol(variable)=self.tokens[self.pos+5].clone() else { unreachable!() };
                        self.pos+=7; let body=self.expression(0,depth+1)?;
                        return self.graph.intern(Node::Derivative { body, variable });
                    }
                    let a = self.group(depth)?;
                    let b = self.group(depth)?;
                    self.graph.intern(Node::Div(a, b))
                }
                "diagonalmatrix" => {
                    let entries = self.arguments(depth)?;
                    self.graph.intern(Node::DiagonalMatrix(entries))
                }
                "constantmatrix" | "scalarmatrix" => {
                    let order = self.group(depth)?;
                    let value = self.group(depth)?;
                    self.graph.intern(if s == "scalarmatrix" {
                        Node::ScalarMatrix(order, value)
                    } else {
                        Node::ConstantMatrix(order, value)
                    })
                }
                "zeromatrix" => {
                    let rows = self.group(depth)?;
                    let cols = self.group(depth)?;
                    self.graph.intern(Node::ZeroMatrix(rows, cols))
                }
                "matrixtensor" | "vectortensor" => {
                    let args = self.arguments(depth)?;
                    if args.len() < 2 {
                        return Err(Error::Parse(self.pos));
                    }
                    self.graph.intern(if s == "vectortensor" {
                        Node::VectorTensor(args)
                    } else {
                        Node::MatrixTensor(args)
                    })
                }
                "scalarproduct" | "vectorproduct" | "outerproduct" => {
                    let left = self.arguments(depth)?;
                    let right = self.arguments(depth)?;
                    if s == "scalarproduct" {
                        let tensor = |entries: &[Id]| match entries {
                            [id] if matches!(&self.graph.nodes[*id], Node::VectorTensor(..)) => {
                                Some(*id)
                            }
                            _ => None,
                        };
                        let (left_tensor, right_tensor) = (tensor(&left), tensor(&right));
                        if left_tensor.is_some() || right_tensor.is_some() {
                            let operand = |entries, tensor: Option<Id>| match tensor {
                                Some(id) => VectorOperand::Tensor(id),
                                None => VectorOperand::Entries(entries),
                            };
                            return self.graph.intern(Node::TensorScalarProduct(
                                operand(left, left_tensor),
                                operand(right, right_tensor),
                            ));
                        }
                    }
                    self.graph.intern(match s.as_str() {
                        "outerproduct" => Node::OuterProduct(left, right),
                        "vectorproduct" => Node::VectorProduct(left, right),
                        _ => Node::ScalarProduct(left, right),
                    })
                }
                "vectortensorsize" => {
                    let vector = self.group(depth)?;
                    self.graph.intern(Node::VectorTensorSize(vector))
                }
                "vectorsize" => {
                    let entries = self.arguments(depth)?;
                    self.graph.intern(Node::VectorSize(entries))
                }
                "vectortensorselector" => {
                    let index = self.group(depth)?;
                    let vector = self.group(depth)?;
                    self.graph.intern(Node::VectorTensorSelector(index, vector))
                }
                "vectorselector" => {
                    let index = self.group(depth)?;
                    let entries = self.arguments(depth)?;
                    self.graph.intern(Node::VectorSelector(index, entries))
                }
                "matrixselector" => {
                    let row = self.group(depth)?;
                    let column = self.group(depth)?;
                    let matrix = self.group(depth)?;
                    self.graph
                        .intern(Node::MatrixSelector([row, column, matrix]))
                }
                "dilog" => {
                    self.expect(Token::Op('_'))?;
                    let order = self.exponent(depth)?;
                    if self.graph.value(order) != Some(Rational::from_integer(2.into())) {
                        return Err(Error::Unsupported("only polylogarithm order 2".into()));
                    }
                    if !matches!(self.peek(), Token::Op('(' | '{'))
                        && self.peek() != &Token::Command("left".into())
                    {
                        return Err(Error::Parse(self.pos));
                    }
                    let argument = self.atom(depth + 1)?;
                    self.graph.intern(Node::Call(s, argument))
                }
                "sqrt" => {
                    let a = self.group(depth)?;
                    self.graph.intern(Node::Call("sqrt".into(), a))
                }
                "sin" | "cos" | "exp" | "ln" | "log" | "det" | "identity" | "trace" | "rank"
                | "rowcount" | "columncount" => {
                    let power = if self.peek() == &Token::Op('^') {
                        self.take();
                        Some(self.exponent(depth)?)
                    } else {
                        None
                    };
                    // Explicit groups avoid the ambiguity of sin x y and implicit products.
                    let grouped = matches!(self.peek(), Token::Op('(' | '{'))
                        || self.peek() == &Token::Command("left".into());
                    if !grouped {
                        return Err(Error::Unsupported(
                            "LaTeX function: use \\sin(x) or \\sin{x}".into(),
                        ));
                    }
                    let a = self.atom(depth + 1)?;
                    let a = self
                        .graph
                        .intern(Node::Call(if s == "ln" { "log".into() } else { s }, a))?;
                    if let Some(b) = power {
                        self.graph.intern(Node::Pow(a, b))
                    } else {
                        Ok(a)
                    }
                }
                "left" => {
                    let close = match self.take() {
                        Token::Op('(') => ')',
                        Token::Op('[') => ']',
                        Token::Op('|') => '|',
                        Token::Op('{') => '}',
                        Token::Command(s) if s == "lfloor" => '⌋',
                        Token::Command(s) if s == "lceil" => '⌉',
                        _ => return Err(Error::Parse(self.pos)),
                    };
                    self.level += 1;
                    let a = self.expression(0, depth + 1)?;
                    self.level -= 1;
                    self.expect(Token::Command("right".into()))?;
                    self.expect(if close == '⌋' {
                        Token::Command("rfloor".into())
                    } else if close == '⌉' {
                        Token::Command("rceil".into())
                    } else {
                        Token::Op(close)
                    })?;
                    if close == '⌋' || close == '⌉' {
                        return self.graph.intern(Node::Call(
                            if close == '⌋' { "floor" } else { "ceil" }.into(),
                            a,
                        ));
                    }
                    if close == '|' {
                        self.graph.intern(Node::Call("abs".into(), a))
                    } else {
                        Ok(a)
                    }
                }
                "lvert" => {
                    let a = self.expression(0, depth + 1)?;
                    self.expect(Token::Command("rvert".into()))?;
                    self.graph.intern(Node::Call("abs".into(), a))
                }
                _ => Err(Error::Parse(self.pos)),
            },
            _ => Err(Error::Parse(self.pos)),
        }
    }
    fn differential(&self) -> Option<String> {
        match self.tokens.get(self.pos..self.pos + 2)? {
            [Token::Symbol(d), Token::Symbol(v)] if d == "d" => Some(v.clone()),
            _ => None,
        }
    }
    fn limits(&mut self, depth: usize) -> Result<(Option<Id>, Option<Id>)> {
        let (mut lower, mut upper) = (None, None);
        while matches!(self.peek(), Token::Op('_' | '^')) {
            let lower_bound = self.take() == Token::Op('_');
            let value = self.exponent(depth + 1)?;
            let slot = if lower_bound { &mut lower } else { &mut upper };
            if slot.replace(value).is_some() {
                return Err(Error::Parse(self.pos));
            }
        }
        Ok((lower, upper))
    }
    fn integral(&mut self, depth: usize) -> Result<Id> {
        let (lower, upper) = self.limits(depth)?;
        if lower.is_some() != upper.is_some() {
            return Err(Error::Parse(self.pos));
        }
        self.integral_stops.push(self.level);
        let body = self.expression(0, depth + 1)?;
        self.integral_stops.pop();
        let variable = self.differential().ok_or_else(|| {
            Error::Unsupported("integral requires a differential, e.g. dx".into())
        })?;
        self.pos += 2;
        self.graph.intern(Node::Integral {
            body,
            variable,
            lower,
            upper,
        })
    }
    fn aggregate(&mut self, depth: usize, product: bool) -> Result<Id> {
        let (lower, upper) = self.limits(depth)?;
        let (Some(lower), Some(upper)) = (lower, upper) else {
            return Err(Error::Parse(self.pos));
        };
        let Node::Equation(symbol, lower) = self.graph.nodes[lower].clone() else {
            return Err(Error::Unsupported("sum/product requires _{i=1}^{n}".into()));
        };
        let Node::Symbol(variable) = self.graph.nodes[symbol].clone() else {
            return Err(Error::Parse(self.pos));
        };
        let body = self.expression(3, depth + 1)?;
        self.graph.intern(Node::Aggregate {
            body,
            variable,
            lower,
            upper,
            product,
        })
    }
    fn environment(&mut self) -> Result<String> {
        self.expect(Token::Op('{'))?;
        let mut name = String::new();
        while let Token::Symbol(s) = self.peek() {
            name.push_str(s);
            self.take();
        }
        self.expect(Token::Op('}'))?;
        if !["matrix", "pmatrix", "bmatrix", "Bmatrix", "vmatrix"].contains(&name.as_str()) {
            return Err(Error::Unsupported(format!("matrix environment {name}")));
        }
        Ok(name)
    }
    fn matrix(&mut self, depth: usize) -> Result<Id> {
        let env = self.environment()?;
        self.level += 1;
        let mut entries = Vec::new();
        let mut widths = Vec::new();
        let mut width = 0;
        loop {
            entries.push(self.expression(0, depth + 1)?);
            width += 1;
            if entries.len() > 64 || width > 8 {
                return Err(Error::Limit);
            }
            match self.take() {
                Token::Op('&') => {}
                Token::Row => {
                    widths.push(width);
                    width = 0;
                    if widths.len() >= 8 {
                        return Err(Error::Limit);
                    }
                }
                Token::Command(s) if s == "end" => {
                    widths.push(width);
                    break;
                }
                _ => return Err(Error::Parse(self.pos)),
            }
        }
        self.level -= 1;
        if self.environment()? != env || widths.iter().any(|n| *n != width) {
            return Err(Error::Invalid(
                "matrix rows must have equal lengths and matching environments".into(),
            ));
        }
        let root = self.graph.intern(Node::Matrix {
            rows: widths.len(),
            cols: width,
            entries,
        })?;
        if env == "vmatrix" {
            self.graph.intern(Node::Call("det".into(), root))
        } else {
            Ok(root)
        }
    }
    fn expression(&mut self, min: u8, depth: usize) -> Result<Id> {
        if depth > MAX_PARSE_DEPTH {
            return Err(Error::Limit);
        }
        let mut a = self.atom(depth + 1)?;
        loop {
            if self.integral_stops.last() == Some(&self.level) && self.differential().is_some() {
                break;
            }
            let (op, l, r, implicit) = match self.peek() {
                Token::Op('=') => ('=', 0, 1, false),
                Token::Op('+') => ('+', 1, 2, false),
                Token::Op('-') => ('-', 1, 2, false),
                Token::Op('*') => ('*', 3, 4, false),
                Token::Op('/') => ('/', 3, 4, false),
                Token::Op('^') => ('^', 7, 6, false),
                Token::Apply(_)
                | Token::Approximate(..)
                | Token::Number(_)
                | Token::Symbol(_)
                | Token::Reference(_)
                | Token::Op('(' | '{' | '[') => ('*', 3, 4, true),
                Token::Command(s)
                    if !["right", "rvert", "end", "rfloor", "rceil"].contains(&s.as_str()) =>
                {
                    ('*', 3, 4, true)
                }
                _ => break,
            };
            if l < min {
                break;
            }
            if !implicit {
                self.take();
            }
            let b = if op == '^' {
                self.exponent(depth + 1)?
            } else {
                self.expression(r, depth + 1)?
            };
            a = self.graph.intern(match op {
                '+' => Node::Add(a, b),
                '-' => Node::Sub(a, b),
                '*' => Node::Mul(a, b),
                '/' => Node::Div(a, b),
                '=' => Node::Equation(a, b),
                _ if matches!(&self.graph.nodes[b],Node::Symbol(s) if s=="T")
                    && matches!(
                        crate::structured::shape(self.graph, a)?,
                        crate::structured::Shape::Matrix(..)
                    ) =>
                {
                    Node::Call("transpose".into(), a)
                }
                _ => Node::Pow(a, b),
            })?;
            if op == '^' && self.peek() == &Token::Op('^') {
                return Err(Error::Parse(self.pos));
            }
        }
        Ok(a)
    }
}

/// A format switch preserves mathematical meaning, or fails without changing a draft.
pub fn convert(source: &str, from: crate::SourceFormat, to: crate::SourceFormat) -> Result<String> {
    let mut g = Graph::default();
    let root = from.parse(&mut g, source)?;
    if crate::dependencies::references(&g, root).is_empty() {
        crate::structured::shape(&g, root)?;
    }
    if from == to {
        return Ok(source.into());
    }
    if to == crate::SourceFormat::Latex {
        return tex(&g, root, 0);
    }
    expression_source(&g, root, 0)
}

fn expression_source(g: &Graph, id: Id, depth: usize) -> Result<String> {
    if depth > 64 {
        return Err(Error::Limit);
    }
    let child = |id| expression_source(g, id, depth + 1);
    let source = match &g.nodes[id] {
        // A stored rational is an atom in the SEG, but a slash is an operator
        // in Expression syntax. Keep powers and division grouped on export.
        Node::Number(n) if n.starts_with('-') || n.contains('/') => format!("({n})"),
        Node::Number(n) | Node::Symbol(n) => n.clone(),
        Node::Reference(name) => format!("@{name}"),
        Node::Call(name, a)
            if ["sin", "cos", "exp", "log", "abs", "sqrt", "dilog"].contains(&name.as_str()) =>
        {
            format!("{name}({})", child(*a)?)
        }
        Node::Equation(a, b) if depth == 0 => format!("{} = {}", child(*a)?, child(*b)?),
        node => {
            let (a, op, b) = match node {
                Node::Add(a, b) => (a, '+', b),
                Node::Sub(a, b) => (a, '-', b),
                Node::Mul(a, b) => (a, '*', b),
                Node::Div(a, b) => (a, '/', b),
                Node::Pow(a, b) => (a, '^', b),
                _ => {
                    return Err(Error::Unsupported(
                        "this expression requires LaTeX mode".into(),
                    ));
                }
            };
            format!("({} {op} {})", child(*a)?, child(*b)?)
        }
    };
    if source.len() > 2048 {
        return Err(Error::Limit);
    }
    Ok(source)
}

/// Serialize a resolved definition for source exchange with external editors.
pub fn source_from_graph(g: &Graph, root: Id) -> Result<String> {
    tex(g, root, 0)
}
fn tex(g: &Graph, id: Id, depth: usize) -> Result<String> {
    if depth > 64 {
        return Err(Error::Limit);
    }
    let f = |id| tex(g, id, depth + 1);
    let out = match &g.nodes[id] {
        Node::Approximate { decimal, precision } => match precision {
            Some(digits) => format!(r"\symbioapprox{{{decimal}:{digits}}}"),
            None => format!(r"\symbioapprox{{{decimal}}}"),
        },
        Node::Number(n) => {
            if let Some((a, b)) = n.split_once('/') {
                format!(r"\frac{{{a}}}{{{b}}}")
            } else {
                n.clone()
            }
        }
        Node::Constant(s) => {
            if s == "pi" {
                "\\pi".into()
            } else {
                "\\exp(1)".into()
            }
        }
        Node::Matrix { cols, entries, .. } => {
            let rows = entries
                .chunks(*cols)
                .map(|row| {
                    row.iter()
                        .map(|id| f(*id))
                        .collect::<Result<Vec<_>>>()
                        .map(|row| row.join(" & "))
                })
                .collect::<Result<Vec<_>>>()?;
            format!("\\begin{{bmatrix}}{}\\end{{bmatrix}}", rows.join(r" \\ "))
        }
        Node::Equation(a, b) => format!("{}={}", f(*a)?, f(*b)?),
        Node::Integral {
            body,
            variable,
            lower,
            upper,
        } => {
            let limits = match (lower, upper) {
                (Some(l), Some(u)) => format!("_{{{}}}^{{{}}}", f(*l)?, f(*u)?),
                _ => String::new(),
            };
            format!(
                "{{\\int{limits}{{{}}}\\,d\\mathit{{{variable}}}}}",
                f(*body)?
            )
        }
        Node::Derivative { body, variable } => format!(
            "{{\\frac{{d}}{{d\\mathit{{{variable}}}}}\\left({}\\right)}}",
            f(*body)?
        ),
        Node::Aggregate {
            body,
            variable,
            lower,
            upper,
            product,
        } => format!(
            "{{\\{}_{{\\mathit{{{variable}}}={}}}^{{{}}}{{{}}}}}",
            if *product { "prod" } else { "sum" },
            f(*lower)?,
            f(*upper)?,
            f(*body)?
        ),
        Node::Reference(s) => format!("\\cell{{{s}}}"),
        Node::Symbol(s) => {
            if s.len() == 1 {
                s.clone()
            } else {
                format!(r"\mathit{{{s}}}")
            }
        }
        Node::Add(a, b) => format!(r"\left({}+{}\right)", f(*a)?, f(*b)?),
        Node::Sub(a, b) => format!(r"\left({}-{}\right)", f(*a)?, f(*b)?),
        Node::Mul(a, b) => format!(r"\left({}\cdot {}\right)", f(*a)?, f(*b)?),
        Node::Div(a, b) => format!(r"\frac{{{}}}{{{}}}", f(*a)?, f(*b)?),
        Node::Pow(a, b) => format!(r"\left({}\right)^{{{}}}", f(*a)?, f(*b)?),
        Node::TensorScalarProduct(left, right) => {
            let vector = |operand: &VectorOperand| -> Result<String> {
                Ok(operand
                    .children()
                    .iter()
                    .map(|id| f(*id))
                    .collect::<Result<Vec<_>>>()?
                    .join(","))
            };
            format!(r"\scalarproduct{{{}}}{{{}}}", vector(left)?, vector(right)?)
        }
        Node::ScalarProduct(left, right)
        | Node::VectorProduct(left, right)
        | Node::OuterProduct(left, right) => {
            let vector = |entries: &[Id]| -> Result<String> {
                Ok(entries
                    .iter()
                    .map(|entry| f(*entry))
                    .collect::<Result<Vec<_>>>()?
                    .join(","))
            };
            format!(
                r"\{}{{{}}}{{{}}}",
                match &g.nodes[id] {
                    Node::OuterProduct(..) => "outerproduct",
                    Node::VectorProduct(..) => "vectorproduct",
                    _ => "scalarproduct",
                },
                vector(left)?,
                vector(right)?
            )
        }
        Node::DiagonalMatrix(entries) => format!(
            r"\diagonalmatrix{{{}}}",
            entries
                .iter()
                .map(|entry| f(*entry))
                .collect::<Result<Vec<_>>>()?
                .join(",")
        ),
        Node::ScalarMatrix(order, value) => {
            format!(r"\scalarmatrix{{{}}}{{{}}}", f(*order)?, f(*value)?)
        }
        Node::ConstantMatrix(order, value) => {
            format!(r"\constantmatrix{{{}}}{{{}}}", f(*order)?, f(*value)?)
        }
        Node::ZeroMatrix(rows, cols) => format!(r"\zeromatrix{{{}}}{{{}}}", f(*rows)?, f(*cols)?),
        Node::MatrixTensor(args) | Node::VectorTensor(args) => format!(
            r"\{}{{{}}}",
            if matches!(&g.nodes[id], Node::VectorTensor(..)) {
                "vectortensor"
            } else {
                "matrixtensor"
            },
            args.iter()
                .map(|id| f(*id))
                .collect::<Result<Vec<_>>>()?
                .join(",")
        ),
        Node::VectorTensorSize(vector) => format!(r"\vectortensorsize{{{}}}", f(*vector)?),
        Node::VectorSize(entries) => format!(
            r"\vectorsize{{{}}}",
            entries
                .iter()
                .map(|entry| f(*entry))
                .collect::<Result<Vec<_>>>()?
                .join(",")
        ),
        Node::VectorTensorSelector(index, vector) => {
            format!(
                r"\vectortensorselector{{{}}}{{{}}}",
                f(*index)?,
                f(*vector)?
            )
        }
        Node::VectorSelector(index, entries) => format!(
            r"\vectorselector{{{}}}{{{}}}",
            f(*index)?,
            entries
                .iter()
                .map(|entry| f(*entry))
                .collect::<Result<Vec<_>>>()?
                .join(",")
        ),
        Node::MatrixSelector([row, column, matrix]) => format!(
            r"\matrixselector{{{}}}{{{}}}{{{}}}",
            f(*row)?,
            f(*column)?,
            f(*matrix)?
        ),
        Node::Apply(name, args) => format!(
            r"\symbioapply{{{name}}}{{{}}}",
            args.iter()
                .map(|arg| f(*arg))
                .collect::<Result<Vec<_>>>()?
                .join(",")
        ),
        Node::Call(name, a) => match name.as_str() {
            "dilog" => format!(r"\operatorname{{Li}}_{{2}}\left({}\right)", f(*a)?),
            "sqrt" => format!(r"\sqrt{{{}}}", f(*a)?),
            "abs" => format!(r"\left|{}\right|", f(*a)?),
            "transpose" => format!(r"\left({}\right)^{{T}}", f(*a)?),
            "inverse" => format!(r"\left({}\right)^{{-1}}", f(*a)?),
            "floor" => format!(r"\lfloor {}\rfloor", f(*a)?),
            "ceil" => format!(r"\lceil {}\rceil", f(*a)?),
            _ => format!(
                r"\{}\left({}\right)",
                if name == "log" { "ln" } else { name },
                f(*a)?
            ),
        },
        _ => {
            return Err(Error::Unsupported(
                "use LaTeX for this structured expression".into(),
            ));
        }
    };
    if out.len() > 2048 {
        return Err(Error::Limit);
    }
    Ok(out)
}
