# Importing files from Wolfram Mathematica

Choose `.nb`, `.wl` or `.m` from the Open dialog. The result opens as an untitled Symbio document. Save As writes a separate `.symbio` file. The CLI requires a new destination and writes the normal document snapshot as JSON.

```sh
cargo run --locked -p symbio-cli -- import-wolfram study.nb migrated.symbio
cargo run --locked -p symbio-cli -- import-wolfram study.wl migrated.symbio
```

The import reads text in source order without running Wolfram Language. It computes results in the same Rust kernel used for ordinary notebook edits. Earlier simple assignments become live cell references. A later supported reassignment gets its own cell. Existing references continue to point to the definition visible at the time of import.

## Supported inputs

- `.nb` uses a top-level `Notebook` with `Cell` and nested `CellGroupData`. The importer reads Input or Code cells containing source strings or common `BoxData` forms. These include multiline lists of boxes, `RowBox`, `FractionBox`, `SuperscriptBox`, `SqrtBox`, and matrix grids enclosed by brackets or parentheses. Input wrappers with supported font and color options preserve the underlying formulas. Titles, headings, list items and plain text are attached to adjacent research notes. Escaped Unicode and long notebook strings are decoded.
- `.wl` and `.m` accept semicolon-separated or line-separated static expressions and simple assignments, with nested Wolfram comments. Arithmetic includes infix and selected full-form functions such as `Plus`, `Times`, `Power` and `Rational`. Use `==` for an equation.
- Integers and fractions remain exact. Decimal input and Wolfram scientific notation `*^` become approximate literals. A positive integer precision after a single backtick is retained when it fits Symbio's supported range.
- Calculus includes `D[expr,x]`, `Integrate[expr,x]`, `Integrate[expr,{x,a,b}]`, `Sum[expr,{x,a,b}]` and `Product[expr,{x,a,b}]`. StandardForm templates for single-variable integrals and first partial derivatives are also converted. The evaluation range follows the Symbio kernel. Single-argument `Echo[expr]` imports the returned expression as a calculation.
- Rectangular matrices up to 8×8 use nested lists, `Det`, `Inverse`, `Transpose`, `IdentityMatrix`, matrix `Dot` and `MatrixPower`. Elementwise matrix multiplication and powers are outside the subset.

When an input cannot be converted, the importer counts it and keeps a bounded excerpt in a research note. Saved output cells and notebook options are ignored. The importer treats delayed definitions, rules, replacements, external package loading, notebook callbacks, dynamic controls and unrecognized box types as outside the supported subset. Later calculations can only use the supported definitions that were imported. A file containing no convertible formula reports an import error.

Source files must be UTF-8, may include a byte-order mark and are limited to 8 MiB for `.nb` or 1 MiB for `.wl` and `.m`. Bounded parsing and the existing notebook source, graph and cell limits apply. Format details are documented by Wolfram. [Notebook format](https://reference.wolfram.com/language/ref/format/NB.html) · [Low-level notebook structure](https://reference.wolfram.com/language/guide/LowLevelNotebookStructure.html) · [Package format](https://reference.wolfram.com/language/ref/menuitem/Package.html)


## Native verification with published notebooks

On macOS, Symbio opened the original `example.nb` from its Open dialog. The notebook header identifies Mathematica 12.1. The verified copy has SHA-256 `717d9198cea424326047c94f9abf55aacebf53c257df8d407ff1c34433883d1e`. [Original notebook at revision 51b0591](https://github.com/dracula/wolfram-notebooks/blob/51b0591509d4f2968f73fb100c38b26e3490f62c/example.nb)

| Mathematica input | Saved Mathematica output | Symbio result after import |
| --- | --- | --- |
| `In[39]` with `x = 2` | `Out[39]` = 2 | 2 |
| `In[42]` with `Echo[2 + 2]` | `Out[42]` = 4 | 4 |

The native notebook showed the authored calculation and imported research notes. The second cell was computed again in the UI. Save As and readback preserved both formulas, both results, and selected title, heading and plain-text notes. The source checksum stayed identical. This comparison uses the saved Mathematica output cells as the reference. The importer reported 35 other inputs for manual review, including custom functions, external code, and color or interface examples.

A second test used the published `10_Integrals.nb` saved by Mathematica 8.0. The previous build reported no convertible formulas. The box-import update recovered four integral definitions. Three displayed a kernel-level unsupported calculation and retained their definitions. The remaining definite integral produced a symbolic result. [Original calculus notebook](https://apmath.github.io/docs/labs/calculus/10_Integrals.nb)


## Recalculating the published Integrals notebook

The macOS Tauri Open dialog loaded the same Mathematica 8.0 `10_Integrals.nb` with SHA-256 `ea76e612f1e5c251635a3a1b356c5959c546670ad2d3f72a37b154a220cb38ea`. Save As preserved all four imported formula sources and notes exactly as in the previous import. The source file retained its original checksum. All four imported formulas now produce results. The original file contains input examples without saved output cells. [Original notebook](https://apmath.github.io/docs/labs/calculus/10_Integrals.nb)

| Previously unsupported input | Exact result from the saved Symbio graph | Wolfram reference |
| --- | --- | --- |
| Indefinite integral of `x^81 + cos(x)` | `x^82/82 + sin(x) + C` | [Wolfram Alpha, identical antiderivative](https://www.wolframalpha.com/input?i=integrate+x%5E81%2Bcos%28x%29+dx) |
| Indefinite integral of `sqrt(x+2)` | `(2/3)(x+2)sqrt(x+2) + C` | [Wolfram Alpha, equivalent power form](https://www.wolframalpha.com/input?i=integrate+sqrt%28x%2B2%29+dx) |
| Definite integral of `x^2 + ln(x)` from 1 to 4 | `18 + 4 ln(4)` after simplification | [Wolfram Alpha, equivalent result 18 + ln(256)](https://www.wolframalpha.com/input?i=integrate+x%5E2%2Bln%28x%29+from+1+to+4) |

The reference was Wolfram Alpha's integral evaluator, which Wolfram documents as using Mathematica's `Integrate` function. SymPy verified exact zero differences between the saved SEG results and the reference expressions on the real comparison domain. Three other inputs still require manual review during import. [Wolfram Integral Calculator](https://www.wolframalpha.com/calculators/integral-calculator)
