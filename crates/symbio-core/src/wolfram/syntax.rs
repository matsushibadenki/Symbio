//! Bounded reader for Wolfram expressions and notebook containers.
use crate::{Error, Result};

#[derive(Debug)]
pub(super) struct Item<'a> {
    pub raw: &'a str,
    pub kind: Kind<'a>,
    pub new_line: bool,
    pub offset: usize,
}

#[derive(Debug)]
pub(super) enum Kind<'a> {
    Word,
    Number,
    String(&'a str),
    Operator,
    Group(char, Vec<Item<'a>>),
}

pub(super) fn read(source: &str) -> Result<Vec<Item<'_>>> {
    Reader {
        source,
        offset: 0,
        budget: 300_000,
    }
    .items(None, 0)
}

struct Reader<'a> {
    source: &'a str,
    offset: usize,
    budget: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.offset..]
    }

    fn trivia(&mut self) -> Result<bool> {
        let start = self.offset;
        loop {
            self.offset = self.source.len() - self.rest().trim_start().len();
            if !self.rest().starts_with("(*") {
                break;
            }
            self.offset += 2;
            let mut nesting = 1;
            while nesting != 0 {
                if self.rest().starts_with("(*") {
                    nesting += 1;
                    self.offset += 2;
                } else if self.rest().starts_with("*)") {
                    nesting -= 1;
                    self.offset += 2;
                } else {
                    self.offset += self
                        .rest()
                        .chars()
                        .next()
                        .ok_or(Error::Parse(self.offset))?
                        .len_utf8();
                }
            }
        }
        Ok(self.source[start..self.offset].contains(['\r', '\n']))
    }

    fn items(&mut self, end: Option<char>, depth: usize) -> Result<Vec<Item<'a>>> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        let mut result = Vec::new();
        loop {
            let new_line = self.trivia()?;
            let start = self.offset;
            let Some(c) = self.rest().chars().next() else {
                return if end.is_none() {
                    Ok(result)
                } else {
                    Err(Error::Parse(start))
                };
            };
            self.offset += c.len_utf8();
            if end == Some(c) {
                return Ok(result);
            }
            self.budget = self.budget.checked_sub(1).ok_or(Error::Limit)?;
            let kind = match c {
                '[' | '{' | '(' => {
                    let close = match c {
                        '[' => ']',
                        '{' => '}',
                        _ => ')',
                    };
                    Kind::Group(c, self.items(Some(close), depth + 1)?)
                }
                ']' | '}' | ')' => return Err(Error::Parse(start)),
                '"' => {
                    let contents = self.offset;
                    loop {
                        let at = self.offset;
                        let ch = self.rest().chars().next().ok_or(Error::Parse(at))?;
                        self.offset += ch.len_utf8();
                        match ch {
                            '"' => break Kind::String(&self.source[contents..at]),
                            '\\' => {
                                self.offset += self
                                    .rest()
                                    .chars()
                                    .next()
                                    .ok_or(Error::Parse(at))?
                                    .len_utf8()
                            }
                            _ => {}
                        }
                    }
                }
                '\\' if self.rest().starts_with('[') => {
                    self.offset += self.rest().find(']').ok_or(Error::Parse(start))? + 1;
                    match &self.source[start..self.offset] {
                        r"\[Times]" | r"\[InvisibleTimes]" | r"\[Minus]" | r"\[Equal]" => {
                            Kind::Operator
                        }
                        _ => Kind::Word,
                    }
                }
                '0'..='9' | '.'
                    if c != '.' || self.rest().starts_with(|ch: char| ch.is_ascii_digit()) =>
                {
                    self.offset += self.rest().bytes().take_while(u8::is_ascii_digit).count();
                    if c != '.' && self.rest().starts_with('.') && !self.rest().starts_with("..") {
                        self.offset += 1;
                        self.offset += self.rest().bytes().take_while(u8::is_ascii_digit).count();
                    }
                    if self.rest().starts_with('`') {
                        self.offset += 1;
                        if self.rest().starts_with('`') {
                            self.offset += 1;
                        }
                        self.offset += self
                            .rest()
                            .bytes()
                            .take_while(|b| b.is_ascii_digit() || *b == b'.')
                            .count();
                    }
                    if self.rest().starts_with("*^") {
                        self.offset += 2;
                        if self.rest().starts_with(['+', '-']) {
                            self.offset += 1;
                        }
                        self.offset += self.rest().bytes().take_while(u8::is_ascii_digit).count();
                    }
                    Kind::Number
                }
                c if c.is_ascii_alphabetic() || c == '$' || c == '`' => {
                    self.offset += self
                        .rest()
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || b"$`".contains(b))
                        .count();
                    Kind::Word
                }
                _ => {
                    if matches!(
                        &self.source[start..self.offset],
                        "=" | ":" | "!" | "<" | ">"
                    ) && self.rest().starts_with('=')
                    {
                        self.offset += 1;
                    }
                    Kind::Operator
                }
            };
            result.push(Item {
                raw: &self.source[start..self.offset],
                kind,
                new_line,
                offset: start,
            });
        }
    }
}

pub(super) fn group<'a, 's>(item: &'a Item<'s>, open: char) -> Option<&'a [Item<'s>]> {
    match &item.kind {
        Kind::Group(c, items) if *c == open => Some(items),
        _ => None,
    }
}

pub(super) fn arguments<'a, 's>(items: &'a [Item<'s>]) -> Vec<&'a [Item<'s>]> {
    if items.is_empty() {
        Vec::new()
    } else {
        items.split(|item| item.raw == ",").collect()
    }
}

pub(super) fn call<'a, 's>(items: &'a [Item<'s>], head: &str) -> Option<&'a [Item<'s>]> {
    let [name, args] = items else {
        return None;
    };
    if name.raw != head {
        return None;
    }
    group(args, '[')
}

pub(super) fn quoted<'s>(items: &[Item<'s>]) -> Option<&'s str> {
    match items {
        [
            Item {
                kind: Kind::String(content),
                ..
            },
        ] => Some(content),
        _ => None,
    }
}

// Decode the string escapes used in supported text and box fragments. Leave
// unknown escapes visible, so the expression reader can reject their semantics.
pub(super) fn string(content: &str) -> String {
    let content = content
        .strip_prefix(r"\<")
        .and_then(|text| text.strip_suffix(r"\>"))
        .unwrap_or(content);
    let mut out = String::new();
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(ch @ ('"' | '\\')) => out.push(ch),
            Some('\n') => {}
            Some('\r') => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            Some(prefix @ ('.' | ':' | '|')) => {
                let width = match prefix {
                    '.' => 2,
                    ':' => 4,
                    _ => 6,
                };
                let digits: String = chars.clone().take(width).collect();
                if digits.len() == width
                    && let Ok(code) = u32::from_str_radix(&digits, 16)
                    && let Some(character) = char::from_u32(code)
                    && !character.is_control()
                {
                    chars.nth(width - 1);
                    out.push(character);
                } else {
                    out.push('\\');
                    out.push(prefix);
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub(super) fn unsupported() -> Error {
    Error::Unsupported("Wolfram input".into())
}
