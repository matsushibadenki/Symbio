//! Static import of a bounded Wolfram Language subset into a separate notebook.
mod expression;
mod syntax;

use crate::{Actor, AppCore, Command, Error, Project, Request, Result, graph::valid_symbol};
use std::{fs::File, io::Read, path::Path};
use syntax::{Item, Kind, arguments, call, group, quoted, string, unsupported};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Notebook,
    Source,
}

impl Format {
    fn max_bytes(self) -> usize {
        match self {
            Self::Notebook => 8 * 1024 * 1024,
            Self::Source => 1024 * 1024,
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        if extension.eq_ignore_ascii_case("nb") {
            Some(Self::Notebook)
        } else if extension.eq_ignore_ascii_case("wl") || extension.eq_ignore_ascii_case("m") {
            Some(Self::Source)
        } else {
            None
        }
    }
}

pub struct Imported {
    pub core: AppCore,
    pub skipped_inputs: usize,
}

pub fn read(path: &Path, format: Format) -> Result<Imported> {
    let name = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Mathematica");
    let mut bytes = Vec::new();
    File::open(path)?
        .take((format.max_bytes() + 1) as u64)
        .read_to_end(&mut bytes)?;
    import(&bytes, format, name)
}

pub fn import(bytes: &[u8], format: Format, name: &str) -> Result<Imported> {
    if bytes.len() > format.max_bytes() {
        return Err(Error::Limit);
    }
    let source =
        std::str::from_utf8(bytes).map_err(|_| Error::Invalid("Wolfram text encoding".into()))?;
    let source = source.trim_start_matches('\u{feff}');
    let items = syntax::read(source)?;
    let mut notebook = Importer {
        core: AppCore::new(Project::empty(&excerpt(name.trim(), 120))?)?,
        bindings: expression::Bindings::new(),
        pending_notes: String::new(),
        skipped: 0,
    };
    match format {
        Format::Notebook => {
            let notebook_args = call(&items, "Notebook").ok_or_else(unsupported)?;
            let Some([cells]) = arguments(notebook_args).first().copied() else {
                return Err(unsupported());
            };
            notebook.cells(group(cells, '{').ok_or_else(unsupported)?)?;
        }
        Format::Source => notebook.statements(&items, source)?,
    }
    let Some(last) = notebook.core.project().current().cells.last() else {
        return Err(Error::Unsupported("no supported Wolfram formulas".into()));
    };
    if !notebook.pending_notes.is_empty() {
        let note = format!("{}\n\n{}", last.note, notebook.pending_notes);
        notebook.apply(Command::Note {
            id: last.id,
            text: excerpt(note.trim(), 4096),
        })?;
    }
    Ok(Imported {
        core: notebook.core,
        skipped_inputs: notebook.skipped,
    })
}

struct Importer {
    core: AppCore,
    bindings: expression::Bindings,
    pending_notes: String,
    skipped: usize,
}

impl Importer {
    fn apply(&mut self, command: Command) -> Result<()> {
        self.core.apply(Request {
            expected_revision: self.core.project().revision,
            actor: Actor::Human,
            command,
        })?;
        Ok(())
    }

    fn note(&mut self, text: &str) {
        let combined = format!("{}\n\n{}", self.pending_notes, text.trim());
        self.pending_notes = excerpt(combined.trim(), 3700);
    }

    fn skip(&mut self, original: &str) {
        self.skipped += 1;
        self.note(&format!(
            "Wolfram input requiring manual review\n{}",
            excerpt(original, 512)
        ));
    }

    fn cells(&mut self, items: &[Item<'_>]) -> Result<()> {
        for cell in arguments(items) {
            let Some(data) = call(cell, "Cell") else {
                self.skip(cell.first().map_or("", |item| item.raw));
                continue;
            };
            let data = arguments(data);
            let Some(content) = data.first().copied() else {
                continue;
            };
            if let Some(group_args) = call(content, "CellGroupData") {
                let Some([group_item]) = arguments(group_args).first().copied() else {
                    return Err(unsupported());
                };
                self.cells(group(group_item, '{').ok_or_else(unsupported)?)?;
                continue;
            }
            let style = data.get(1).and_then(|style| quoted(style));
            match style {
                Some("Input" | "Code") => {
                    if let Some(text) = quoted(content) {
                        self.box_input(&string(text), content[0].raw)?;
                    } else if let Some(boxes) = call(content, "BoxData") {
                        self.box_data(boxes, content[1].raw)?;
                    } else {
                        self.skip(content.first().map_or("", |item| item.raw));
                    }
                }
                Some(
                    "Title" | "Subtitle" | "Chapter" | "Section" | "Subsection" | "Subsubsection"
                    | "Text" | "Item" | "Subitem" | "Subsubitem" | "ItemNumbered",
                ) => {
                    if let Some(text) = quoted(content) {
                        self.note(&string(text));
                    } else if let Some(parts) = call(content, "TextData")
                        && let Some(text) = text_data(parts)
                    {
                        self.note(&text);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn box_data(&mut self, boxes: &[Item<'_>], original: &str) -> Result<()> {
        // StandardForm can store several input lines as a list of boxes.
        if let [list] = boxes
            && let Some(entries) = group(list, '{')
        {
            let entries = arguments(entries);
            for line in entries.split(|part| {
                quoted(part)
                    .is_some_and(|s| matches!(s, r"\[IndentingNewLine]" | r"\n" | "\n" | "\r\n"))
            }) {
                let pieces = line
                    .iter()
                    .map(|part| box_source(part))
                    .collect::<Result<Vec<_>>>();
                match pieces {
                    Ok(pieces) => self.box_input(&pieces.join(" "), original)?,
                    Err(_) => self.skip(
                        line.first()
                            .and_then(|part| part.last())
                            .map_or(original, |item| item.raw),
                    ),
                }
            }
            return Ok(());
        }
        match box_source(boxes) {
            Ok(expr) => self.box_input(&expr, original),
            Err(_) => {
                self.skip(original);
                Ok(())
            }
        }
    }

    fn box_input(&mut self, expression: &str, original: &str) -> Result<()> {
        match syntax::read(expression) {
            Ok(items) => self.statements(&items, expression),
            Err(_) => {
                self.skip(original);
                Ok(())
            }
        }
    }

    fn statements(&mut self, items: &[Item<'_>], source: &str) -> Result<()> {
        let mut start = 0;
        for (index, item) in items.iter().enumerate() {
            let separator = item.raw == ";";
            let line_break =
                index > start && item.new_line && can_start(item) && can_end(&items[index - 1]);
            if separator || line_break {
                self.statement(&items[start..index], source)?;
                start = index + usize::from(separator);
            }
        }
        self.statement(&items[start..], source)
    }

    fn statement(&mut self, items: &[Item<'_>], source: &str) -> Result<()> {
        let (Some(first), Some(last)) = (items.first(), items.last()) else {
            return Ok(());
        };
        let original = &source[first.offset..last.offset + last.raw.len()];
        let assignment = match items {
            [lhs, eq, rest @ ..] if expression::symbol(lhs.raw) && matches!(eq.raw, "=" | ":=") => {
                Some((lhs.raw, eq.raw, rest))
            }
            _ => None,
        };
        let uses = assignment.map_or(items, |(_, _, rhs)| rhs);
        let mut bindings = self.bindings.clone();
        if let Some((name, _, _)) = assignment {
            bindings.entry(name.to_owned()).or_insert(None);
        }
        let converted = if assignment.is_some_and(|(_, op, _)| op != "=") {
            Err(unsupported())
        } else {
            expression::translate(uses, &bindings)
        };
        let name = assignment.map(|(name, _, _)| name).unwrap_or("wolfram");
        let id = self.core.project().next_cell;
        let used = |name: &str| {
            self.core
                .project()
                .current()
                .cells
                .iter()
                .any(|cell| cell.name == name)
        };
        let name = if valid_symbol(name) && !used(name) {
            name.to_owned()
        } else {
            (id..)
                .map(|n| format!("wolfram_{n}"))
                .find(|candidate| !used(candidate))
                .ok_or(Error::Limit)?
        };
        let imported = match converted {
            Ok((source, matrix)) => {
                if self.core.project().current().cells.len() >= 128 {
                    return Err(Error::Limit);
                }
                let imported = self
                    .apply(Command::DefineLatex {
                        id: None,
                        name: name.clone(),
                        source,
                    })
                    .is_ok();
                imported.then_some(matrix)
            }
            Err(_) => None,
        };
        if let Some((symbol, _, _)) = assignment {
            self.bindings
                .insert(symbol.into(), imported.map(|matrix| (name, matrix)));
        }
        if imported.is_some() {
            let notes = std::mem::take(&mut self.pending_notes);
            let text = format!("{notes}\n\nWolfram source\n{}", excerpt(original, 1024));
            self.apply(Command::Note {
                id,
                text: excerpt(text.trim(), 4096),
            })?;
        } else {
            self.skip(original);
        }
        Ok(())
    }
}

fn can_start(item: &Item<'_>) -> bool {
    matches!(
        item.kind,
        Kind::Word | Kind::Number | Kind::String(_) | Kind::Group('{' | '(', _)
    )
}

fn can_end(item: &Item<'_>) -> bool {
    matches!(
        item.kind,
        Kind::Word | Kind::Number | Kind::String(_) | Kind::Group(..)
    )
}

fn excerpt(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        text.to_owned()
    } else {
        format!(
            "{}…",
            &text[..text.floor_char_boundary(limit - '…'.len_utf8())]
        )
    }
}

fn text_data(items: &[Item<'_>]) -> Option<String> {
    let [list] = items else {
        return None;
    };
    let mut out = String::new();
    for entry in arguments(group(list, '{')?) {
        if let Some(text) = quoted(entry) {
            out.push_str(&string(text));
        } else if let Some(text) = call(entry, "StyleBox")
            && let Some(text) = arguments(text).first().and_then(|part| quoted(part))
        {
            out.push_str(&string(text));
        }
    }
    Some(out)
}

fn box_source(items: &[Item<'_>]) -> Result<String> {
    if let Some(text) = quoted(items) {
        return Ok(string(text).replace(r"\[IndentingNewLine]", "\n"));
    }
    if let Some(args) = call(items, "StyleBox")
        && let [contents, options @ ..] = arguments(args).as_slice()
        && options.iter().all(|option| {
            matches!(
                option.first().map(|item| item.raw),
                Some(
                    "FontSize"
                        | "FontWeight"
                        | "FontSlant"
                        | "FontFamily"
                        | "FontColor"
                        | "Background"
                )
            )
        })
    {
        return box_source(contents);
    }
    for (head, kind) in [
        ("RowBox", 0),
        ("FractionBox", 1),
        ("SuperscriptBox", 2),
        ("SqrtBox", 3),
    ] {
        let Some(args) = call(items, head) else {
            continue;
        };
        match (kind, arguments(args).as_slice()) {
            (0, [[list]]) => {
                let mut boxes = arguments(group(list, '{').ok_or_else(unsupported)?);
                boxes.retain(|part| {
                    !quoted(part).is_some_and(|part| {
                        part == r"\[NoBreak]" || part.trim_matches([' ', '\t']).is_empty()
                    })
                });
                if let [prefix, contents] = boxes.as_slice()
                    && let Some(integral) = integral_box(prefix, contents)?
                {
                    return Ok(integral);
                }
                if let [prefix, contents] = boxes.as_slice()
                    && let Some(args) = call(prefix, "SubscriptBox")
                    && let [sign, variable] = arguments(args).as_slice()
                    && quoted(sign) == Some(r"\[PartialD]")
                    && let Some(variable) = quoted(variable).filter(|name| expression::symbol(name))
                {
                    return Ok(format!("D[{},{}]", box_source(contents)?, variable));
                }
                if let [left, grid, right] = boxes.as_slice()
                    && matches!(
                        (quoted(left), quoted(right)),
                        (Some("("), Some(")")) | (Some("["), Some("]"))
                    )
                    && let Some(grid) = call(grid, "GridBox")
                {
                    return matrix_boxes(grid);
                }
                return boxes
                    .iter()
                    .map(|part| box_source(part))
                    .collect::<Result<Vec<_>>>()
                    .map(|pieces| pieces.join(" "));
            }
            (1, [a, b]) => return Ok(format!("({})/({})", box_source(a)?, box_source(b)?)),
            (2, [a, b]) => return Ok(format!("({})^({})", box_source(a)?, box_source(b)?)),
            (3, [a]) => return Ok(format!("Sqrt[{}]", box_source(a)?)),
            _ => return Err(unsupported()),
        }
    }
    Err(unsupported())
}

fn integral_box(prefix: &[Item<'_>], contents: &[Item<'_>]) -> Result<Option<String>> {
    let limits = if quoted(prefix) == Some(r"\[Integral]") {
        None
    } else if let Some(args) = call(prefix, "SubsuperscriptBox")
        && let [sign, lower, upper] = arguments(args).as_slice()
        && quoted(sign) == Some(r"\[Integral]")
    {
        Some((box_source(lower)?, box_source(upper)?))
    } else {
        return Ok(None);
    };
    let [row] = call(contents, "RowBox").ok_or_else(unsupported)? else {
        return Err(unsupported());
    };
    let integrand = arguments(group(row, '{').ok_or_else(unsupported)?);
    let Some((differential, body)) = integrand.split_last() else {
        return Err(unsupported());
    };
    let [row] = call(differential, "RowBox").ok_or_else(unsupported)? else {
        return Err(unsupported());
    };
    let variable = match arguments(group(row, '{').ok_or_else(unsupported)?).as_slice() {
        [sign, variable] if quoted(sign) == Some(r"\[DifferentialD]") => quoted(variable)
            .filter(|name| expression::symbol(name))
            .ok_or_else(unsupported)?,
        _ => return Err(unsupported()),
    };
    let body = body
        .iter()
        .map(|part| box_source(part))
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    let spec = match limits {
        Some((lower, upper)) => format!("{{{variable},{lower},{upper}}}"),
        None => variable.to_owned(),
    };
    Ok(Some(format!("Integrate[{body},{spec}]")))
}

fn matrix_boxes(items: &[Item<'_>]) -> Result<String> {
    let parts = arguments(items);
    let Some([grid]) = parts.first().copied() else {
        return Err(unsupported());
    };
    let rows = arguments(group(grid, '{').ok_or_else(unsupported)?);
    let rows = rows
        .iter()
        .map(|row| {
            let [row] = *row else {
                return Err(unsupported());
            };
            let row = arguments(group(row, '{').ok_or_else(unsupported)?);
            let entries = row
                .iter()
                .map(|entry| box_source(entry))
                .collect::<Result<Vec<_>>>()?;
            Ok(format!("{{{}}}", entries.join(",")))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("{{{}}}", rows.join(",")))
}
