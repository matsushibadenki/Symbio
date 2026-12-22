# Importing files from Wolfram Mathematica

Choose `.nb`, `.wl` or `.m` from the Open dialog. The result opens as an untitled Symbio document. Save As writes a separate `.symbio` file. The CLI requires a new destination and writes the normal document snapshot as JSON.

```sh
cargo run --locked -p symbio-cli -- import-wolfram study.nb migrated.symbio
cargo run --locked -p symbio-cli -- import-wolfram study.wl migrated.symbio
```

The import reads text in source order without running Wolfram Language. It computes results in the same Rust kernel used for ordinary notebook edits. Earlier simple assignments become live cell references. A later supported reassignment gets its own cell. Existing references continue to point to the definition visible at the time of import.

## Supported inputs

- `.nb` uses a top-level `Notebook` with `Cell` and nested `CellGroupData`. The importer reads Input or Code cells containing source strings or common `BoxData` forms. These include `RowBox`, `FractionBox`, `SuperscriptBox`, `SqrtBox`, and matrix grids enclosed by brackets or parentheses. Titles, headings and plain-text portions of Text cells are appended to adjacent research notes.
- `.wl` and `.m` accept semicolon-separated or line-separated static expressions and simple assignments, with nested Wolfram comments. Arithmetic includes infix and selected full-form functions such as `Plus`, `Times`, `Power` and `Rational`. Use `==` for an equation.
- Integers and fractions remain exact. Decimal input and Wolfram scientific notation `*^` become approximate literals. A positive integer precision after a single backtick is retained when it fits Symbio's supported range.
- Calculus includes `D[expr,x]`, `Integrate[expr,x]`, `Integrate[expr,{x,a,b}]`, `Sum[expr,{x,a,b}]` and `Product[expr,{x,a,b}]`. The supported evaluation range is the same as for authored Symbio expressions.
- Rectangular matrices up to 8×8 use nested lists, `Det`, `Inverse`, `Transpose`, `IdentityMatrix`, matrix `Dot` and `MatrixPower`. Elementwise matrix multiplication and powers are outside the subset.

When an input cannot be converted, the importer counts it and keeps a bounded excerpt in a research note. Saved output cells and notebook options are ignored. The importer treats delayed definitions, rules, replacements, external package loading, notebook callbacks, dynamic controls and unrecognized box types as outside the supported subset. Later calculations can only use the supported definitions that were imported. A file containing no convertible formula reports an import error.

Source files must be UTF-8, may include a byte-order mark and are limited to 1 MiB. Bounded parsing and the existing notebook source, graph and cell limits apply. Format details are documented by Wolfram. [Notebook format](https://reference.wolfram.com/language/ref/format/NB.html) · [Low-level notebook structure](https://reference.wolfram.com/language/guide/LowLevelNotebookStructure.html) · [Package format](https://reference.wolfram.com/language/ref/menuitem/Package.html)
