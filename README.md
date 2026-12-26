# Symbio · Symbolic Intelligence Workbench

Symbio is a research notebook for reproducible mathematics. Write formulas in LaTeX or expressions, connect cells, explore assumptions on separate branches and replay calculations from source. The Tauri desktop app, CLI and AI tools share the Rust calculation kernel.

[Build and run](#build-and-run) · [Workspace](#using-the-workspace) · [Reproduce a calculation](#reproduce-a-calculation) · [Roadmap](docs/roadmap.md)

## License and third-party components

Symbio's original application code is licensed under the **MIT License**; see [LICENSE](LICENSE) for the full terms. MIT permits use, copying, modification, distribution, sublicensing and commercial use, provided the copyright and permission notices are retained in copies or substantial portions. The software is provided "AS IS", without warranty, and the authors disclaim liability as stated in the license.

Third-party components retain their own copyrights and licenses. Symbio's MIT license does not replace those terms. The following inventory covers the direct external Rust dependencies of the current workspace, the bundled formula editor/fonts and the optional handwriting runtime. Versions are recorded in `Cargo.lock` or the vendored asset provenance.

| Component | License | Notice / distribution terms |
| --- | --- | --- |
| MathLive 0.111.4 | MIT | Preserve Arno Gourdol's copyright and the [bundled license](apps/desktop/ui/vendor/mathlive/LICENSE.txt). |
| KaTeX assets/fonts bundled with MathLive | MIT | Preserve Khan Academy and contributors' copyright and the [bundled license](apps/desktop/ui/vendor/mathlive/KaTeX-LICENSE.txt). |
| ONNX Runtime 1.23.2 (optional local native library) | MIT | Preserve Microsoft Corporation's copyright, license and any accompanying third-party notices when distributing the runtime. The runtime is not bundled in this repository. |
| `ort` 2.0.0-rc.11 and its `ort-sys` binding | MIT OR Apache-2.0 | Alternative licenses; retain the applicable upstream license and notices. |
| `image` 0.25.10 | MIT OR Apache-2.0 | Alternative licenses; retain the applicable upstream license and notices. |
| `tauri`, `tauri-build`, `tauri-plugin-dialog` | Apache-2.0 OR MIT | Alternative licenses; retain the applicable upstream license and notices. |
| `wgpu`, `naga`, `num-bigint`, `num-rational`, `num-traits`, `serde`, `serde_json`, `sha2`, `sys-locale`, `tempfile`, `thiserror`, `uuid` | MIT OR Apache-2.0 | Alternative licenses; retain the applicable upstream license and notices. |
| `reqwest` | MIT OR Apache-2.0 | Alternative licenses; retain the applicable upstream license and notices. |
| `pollster` | Apache-2.0 / MIT (upstream dual-license declaration) | Retain the applicable upstream license and notices. |
| `bytemuck`, `objc2-app-kit` | Zlib OR Apache-2.0 OR MIT | Alternative licenses; retain the applicable upstream license and notices. |
| `quick-xml` | MIT | Retain the upstream copyright and permission notice. |

For Apache-2.0 distributions, include the license, retain required attribution and any applicable NOTICE content, and identify modified files. Apache-2.0 includes an express patent license and patent-litigation termination provisions. For the Zlib option, do not misrepresent the origin, mark altered source versions, and retain the notice in source distributions. Full upstream license texts govern; this table is a summary, not a replacement.

Transitive dependencies and platform-specific bundled components also retain their own terms; this direct-dependency inventory is not a complete release notice bundle. Before distributing binaries, collect the licenses and required notices for the actual locked dependency graph, target platform and any separately packaged runtime. Reused ThreeX/ATOM code must retain any existing third-party attribution.

**Handwriting models are separate from library licenses.** The ink-on application code is Apache-2.0, but the upstream CoMER checkpoint, training-data and derivative-weight redistribution terms have not been fully established here. Model weights are optional local development artifacts and are not distributed under Symbio's MIT license. Model redistribution clearance remains pending; see [model provenance and limitations](docs/handwriting.md).

<details><summary>Earlier development screenshots</summary>

<img src="docs/images/symbio-image.png">
<img src="docs/images/symbio-image2.png">

</details>

Symbio is an early reproducible derivation and research notebook built with Tauri 2 and Rust. It keeps mathematical meaning, assumptions and research history together, with the same Rust kernel serving both the desktop UI and CLI. It reuses ThreeX's wgpu renderer and ATOM's native panel infrastructure.

The Semantic Expression Graph (SEG) is the source of truth for notebook calculations. The desktop and CLI share the `symbio-research` crate for optional model-assisted research. It runs scratch calculations through `symbio-core`. The CLI also exposes those calculations over MCP. Full Mathematica compatibility and formal proof checking remain outside the current implementation.

## Screenshots

**Notebook workspace** — Typeset definitions and exact results alongside assumptions and the cell dependency graph.

![Symbio notebook with typeset formulas and the cell dependency graph](docs/screenshots/workspace-ja.png)

**3D visualization** — The full typeset equation sits above the height-colored surface. Its card scrolls independently in narrow panels.

![A Gaussian hill and valley with their equation overlaid on the 3D graph](docs/screenshots/surface-3d-ja.jpg)

**Handwritten formula input** — Ranked handwriting recognition candidates, an editable MathLive formula and a Rust-backed preview before explicit insertion and calculation.

![Symbio handwriting input and formula preview](docs/screenshots/handwriting-ja.jpg)

## Build and run

Generate the unsigned macOS development app locally. Rust/Cargo, Xcode Command Line Tools and Python 3 are required. No Node/npm frontend build is needed.

```sh
python3 scripts/build-dev-app.py
open target/debug/Symbio.app
```

To open a specific document, create its parent directory first, then run:

```sh
cargo run --locked -p symbio-desktop -- --project /absolute/path/study.symbio
```

If the document does not exist, Symbio creates polynomial and `sqrt(x^2)` examples. Without a project argument, it reopens the last remembered file if available and otherwise uses `workspace.symbio` in Tauri's application data directory, normally `~/Library/Application Support/dev.symbio.workbench/` on macOS. Dock layouts are stored in `dock-layout.json` in the application configuration directory. Set `SYMBIO_LAYOUT_PATH` to isolate layout persistence during testing.

The toolbar supports English, Japanese and Simplified Chinese. Expression mode requires explicit multiplication (`2*x`); LaTeX mode also accepts `2x` and previews formulas while editing. Select a cell from Objects or its numbered button to expose calculation controls. Use the pencil to edit source, the checkmark to apply edits, and **⌘S** to save. Windows and Linux builds have not been tested.

## Using the workspace

- **Left:** Add and select expressions, configure variable domains, nonzero conditions and dimensions `[M,L,T]`. Branches let you edit expressions and assumptions independently.
- **Center:** Edit source, view typeset formulas and results, and write research notes. Operations include simplification, differentiation, supported definite and indefinite integrals, matrix operations, equations up to degree two and float64 evaluation. **⌘Enter** computes the current expression. Use per-variable fields for exact substitution or numeric evaluation. Symbolic evaluation does not implicitly consume those values.
- **Right:** Inspect SEG nodes referenced by inputs and outputs, together with operation history. History records the human/AI actor, branch, revision and engine. Example results are also computed in Rust.
- Drag panel tabs to join a tab group at the center, split along an edge, or float outside the workspace as a native window. The placement menu offers the same operations. Closing a floating window returns its panel to the dock.
- Resize splitters by dragging or using arrow keys. Language, layout and window placement are persisted.
- The plot and surface buttons open the same dockable **Graphs** tab. Choose **2D** for a real curve in x (including `y = f(x)`) or **3D** for a surface. The playback bar sweeps the selected x range over eight seconds. Play, pause or scrub to inspect the growing curve or surface at a fixed scale. The 2D readout reports the sampled y value and shows a dash for a missing sample. Rust retains the 1,024 curve samples or the surface mesh and wgpu renders the sweep locally.

For the dilogarithm, enter `dilog(x)` in Expression mode or `\operatorname{Li}_{2}(x)` in LaTeX mode. Both display as Li₂(x). Use **Numeric evaluation** or the plot icon for real arguments up to and including 1. Samples with arguments above 1 fall outside the real-valued plot. See [DLMF §25.12(i)](https://dlmf.nist.gov/25.12.i).
- The JSON icon displays the complete document for inspection and selection. Choose a document path through the CLI or startup arguments.

Use the new-document icon immediately left of the folder icon, or **⌘/Ctrl+N**, to start an empty, untitled document without sample equations or assumptions. Its first Save opens a location picker. New and Open retain existing documents, including their unsaved changes.

Use the folder icon or **⌘/Ctrl+O** to open a `.symbio` document. Use **⇧⌘/Ctrl+S** or the Save As icon to choose a new location. Subsequent saves use that location; Save As preserves document history and session Undo. The save-status tooltip shows the full active path. The next launch restores the last opened or saved-as document when it still exists; `--project` overrides this preference.

The document picker beside the title keeps up to **16 documents** open in one session. Each retains its SEG, branches, results, unsaved changes, file lock and independent Undo/Redo stack in Rust. A filled circle marks edits; an empty circle marks an untitled document. New/Open activates another document without requiring the current one to be saved. Selecting an already-open file activates its existing document instead of loading a duplicate. Switches apply pending editor drafts first; invalid drafts block the switch.

The × beside the picker closes the current document. Modified documents offer **Save and Continue** or **Cancel**. Untitled documents also require a save location. Cancelling either dialog preserves the document. Closing the last document creates a fresh empty one. App window closure and the app's Quit menu are blocked while any open document has unsaved edits, including inactive documents. Save each modified document before quitting.

After an interruption, **Document Recovery** lists the last applied edits for modified documents, including untitled and inactive ones. The window opens automatically when recovery copies are available and can be reopened from the history icon beside Save As. Select **Restore** to open a copy as a separate unsaved document, then use **Save As** to keep it. The original file is left intact, including any external edits. Recovery captures the notebook, branches, results and recorded history. Unapplied editor drafts, session Undo/Redo and the full set of open tabs are outside the recovery snapshot.

Opening a new file validates and locks it before adding it. Invalid files, lock conflicts and save failures leave open documents available. Delayed edits and snapshots from previous document generations are rejected. Layout and 3D camera/range settings remain shared session view state; selecting a document updates the graph and samples its selected cell.

Saving applies pending expression and note edits. Syntax errors cancel the save, and closing with unsaved changes is blocked. Apply pending edits before switching branches, undoing, redoing or deleting cells. Document Undo/Redo covers the most recent 32 operations in the current session.

## Import a Mathematica notebook

Use **Open** to choose a Wolfram Mathematica `.nb` notebook, `.wl` source file or legacy `.m` source file. Symbio opens supported input in a separate untitled document. Edit the imported formulas and use **Save As** to create a `.symbio` file.

The importer reads UTF-8 text and translates a bounded subset into Symbio formulas. It covers arithmetic, equations, selected elementary functions and calculus, and small rectangular matrices. Earlier scalar and matrix assignments can become cell references. Notebook text and excerpts from skipped inputs appear in research notes. Symbio calculates each imported cell with its own kernel. Package execution, dynamic boxes, saved outputs and styling are outside the import scope.

```sh
cargo run --locked -p symbio-cli -- import-wolfram study.nb migrated.symbio
```

See [supported Mathematica inputs](docs/wolfram-import.md) and the [Mathematica comparison](docs/roadmap.md#wolfram-mathematicaとの機能比較).

## Reading and calculating

The notebook prioritizes typeset definitions and labelled results. Source syntax stays behind each cell's pencil; new cells open their editor automatically. Only the selected cell exposes calculation controls. Selecting an object or a reference reveals its notebook cell. Applying source or running a successful operation returns to the reading view, while invalid drafts keep their editor and hide previous outputs.

The derivative and integral controls follow the selected variable. Multivariable expressions use partial-derivative notation. **≈** opens individual numeric fields for the expression's free variables; enter every value and press Evaluate. No JSON is required, and the result retains its bindings, trust status and precision. The right inspector puts Uses / Used by relationships first, with the full graph, SEG internals and audit history available on demand. These are display changes; the Rust calculations and saved mathematical objects are unchanged.

## Math keyboard

Open the pencil on a cell to edit its source, then use the keyboard icon below the source field. Templates can wrap selected source in fractions, powers, roots or absolute values and select the next argument. The keyboard includes numbers, operators, elementary functions, cursor movement, deletion and input-specific Undo/Redo. In LaTeX mode, the calculus and matrix tabs insert directly computable templates. Use **Tab / Shift+Tab** to move between `□` placeholders.

The research-note keyboard also preserves templates from the supplied `mathkeyboard.html` in its **Notation** tab, including fractions, integrals, limits, sums and sets. The computational palette contains supported syntax; unsupported reference notation produces an explicit error. Fill every `□` before computing.

Select **LaTeX** input mode to parse supported notation into SEG in Rust and preview it as MathML. Apply the source with the checkmark, or directly invoke a mathematical operation. In a research note, use the preview icon to render LaTeX and **+** to create a separate computational cell while retaining the note. No connection to the original website or MathJax is required. Input Undo/Redo is independent of document history and retains the most recent 32 edits.

### Formula snippets

Open **Snippets** from the notebook toolbar. Browse **Mathematics** or **Physics**, or search within the selected subject by formula name or notation such as `Li2`. Select an entry to preview its typeset form, then choose **Add to notebook** to create an editable LaTeX cell. Physical quantities remain variables. Set their values, dimensions and domains in the notebook for your calculation.

### Supported LaTeX

Switching source formats converts through the Rust semantic representation. For example, `sqrt(x^2)` becomes LaTeX with its square-root meaning preserved. Conversion rejects structures that Expression mode cannot represent, such as integral and matrix nodes, and retains the original input.

Example: `\frac{x^{3}+2x^{2}-5x}{2}` → formula preview → differentiation → `3/2*x^2 + 2*x - 5/2`.

- Arithmetic, fractions `\frac{a}{b}`, roots `\sqrt{x}`, powers `x^{2}`, implicit multiplication `2x`, parentheses, brackets and braces.
- `\sin(x)`, `\cos(x)`, `\exp(x)`, `\ln(x)`, `\log(x)` (natural logarithm), `\sin^{2}(x)` and `\left|x\right|`. Function arguments must be grouped.
- `$...$`, `$$...$$`, `\(...\)`, `\[...\]`, `\left(...\right)` and LaTeX spacing commands.
- Supported Greek letters map to variables named `alpha`, `beta`, `gamma`, `delta`, `theta`, `lambda`, `mu`, `sigma` and `omega`. For example, bind `\theta` using `{"theta":2}`. `xy` means `x*y`. `\pi` is the circle constant, and `x_1` is a subscripted variable.
- Definite integrals such as `\int_{0}^{1}{x^{2}}\,dx` → `1/3`. Indefinite integrals such as `\int{x^{2}}\,dx` return an antiderivative with an arbitrary-constant condition. Supported integrands include polynomials, constants and selected sin/cos/exp expressions. General rational-function and improper integrals are unsupported.
- Derivative notation `\frac{d}{dx}(x^{3})` and `\frac{\partial}{\partial x}(x^{3})`; finite integer sums `\sum_{i=1}^{5}{i}` and products `\prod_{i=1}^{5}{i}`, with at most 256 terms.
- Matrices such as `\begin{bmatrix}1 & 2 \\ 3 & 4\end{bmatrix}`. Supported environments are matrix/pmatrix/bmatrix/Bmatrix/vmatrix. Operations include addition, subtraction, multiplication, scalar scaling/division, transpose, integer powers, determinant and inverse. Matrices are limited to 8×8 and powers to −16…16. Inverse and determinants of matrices larger than 2×2 require rational entries.
- Equations such as `x^{2}-5x+6=0` remain SEG relations. Select **x = ?** to obtain `{2,3}`. Solving supports rational-coefficient, single-variable polynomials up to degree two over the reals. Identities, complex solutions and general simultaneous equations are unsupported.
- Limits, arbitrary TeX macros, multiple-integral symbols and higher-order derivative notation are unsupported.
- Fill all `□` placeholders before computing. Group multi-character exponents, for example `x^{12}`. Each source is limited to 2,048 UTF-8 bytes, 512 tokens and nesting depth 64. Preview does not mutate the document or certify mathematical definedness or correctness.

MathML typesets fractions, integral limits, matrices and equations. The formula focus view provides adjustable display size. Long formulas scroll horizontally instead of breaking across lines.

## Cell references and automatic recalculation

Reference another cell's authored definition with `@name` in Expression mode or `\cell{name}` in LaTeX mode. Cell names and ordinary variables are separate: `x` is a variable, while `@x` refers to the cell named `x`.

| Cell | Expression source | Initial result |
| --- | --- | --- |
| `a` | `2` | `2` |
| `b` | `@a+3` | `5` |
| `c` | `@a*@b` | `10` |

Apply `4` to `a`, and `b` becomes `7` while `c` becomes `28`. References expand definitions before transformation, so a consumer can differentiate or integrate a referenced formula, for example `\frac{d}{dx}(\cell{f})`. Integral and sum variables retain their surrounding scope.

The inspector displays a directed cell dependency graph. Arrows point from a definition to its consumers. Select a node to inspect it, open the graph in a separate native window with adjustable zoom, or use the recalculation button to run all cells. Each cell also shows its direct references, an expandable resolved definition and the revision of its latest calculation attempt.

Applying source or assumption edits recalculates affected cells in dependency order, reusing their saved operation, variable and numeric bindings. Independent cells retain their results. New definitions default to Compute. Calculation recipes and error states persist across saves and branches. Older documents recover recipes from their audit history when the original parameters are available; otherwise select an operation once to establish a reproducible recipe.

Missing references, cycles, duplicate names and deletion of referenced cells are rejected atomically. Renaming a cell updates its reference tokens while preserving cell IDs and ordinary variables. If automatic recalculation encounters a mathematical or unsupported-operation error, the edited definition remains available, affected stale outputs are cleared and an error is shown. Correcting the inputs or assumptions retries the saved calculation. Resource-limit failures roll back the edit. Pending editor drafts are applied explicitly before they affect other cells.

## Editing directly from the dependency graph

Select a graph node to edit its cell in the inspector, or expand the diagram into its native window with an editor alongside it. Edit the name and Expression / LaTeX source, preview the mathematical notation, or use the math keyboard. Apply runs the existing revision-checked definition command and replays affected cells' saved calculations. Discard restores the saved source; incomplete drafts do not change the graph or its results. A source/name/format change made in another panel is detected before a draft can overwrite it. Closing the graph window is blocked while its draft is pending; apply or discard first. The window's Save button saves the shared document.

The inspector shows live / total SEG counts and the number of unused nodes. Its collection button, also available in the graph window, removes unused structure across the entire document while retaining all branches, input definitions, expanded references, output roots and calculation metadata. Automatic collection runs after successful mutations once the arena has at least 2,048 nodes and at least 256 are unused. If an operation reaches the node limit, the runtime discards the partial attempt, collects the original valid graph and retries once. A failed retry leaves the document unchanged. Previews can collect their isolated working copy without changing the document.

Cell IDs remain stable. SEG node IDs can change during collection and must be interpreted with their document revision. Undo/Redo snapshots retain their own graphs, so collection does not delete reversible research states; their existing 32-state limit still applies. Direct subexpression manipulation and graph-edge editing remain planned.

## 3D surfaces in the central workspace

The default workspace has three columns: Objects on the left, a wide Notebook / Graphs tab group in the center, and Structure & history on the right. Notebook is initially selected. Both central panels can still be split, docked or floated independently. Use **Reset workspace** to apply this default to an existing saved layout. Select a cell from its menu, use a cell's cube button, or press **+** to add an `sin(a·x) cos(y)` example. Expression / LaTeX definitions and resolved cell references use the same SEG as computation. Scalar expressions are shown as `z = f(x, y)`; explicit equations such as `z=x^2-y^2` are also accepted.

For a surface such as `z=a(x^2-y^2)`, open **Surface parameters** in the 3D toolbar. Each free scalar besides x and y starts at 1 and has a slider from −5 to 5 in steps of 0.01. The same symbol controls all selected comparison surfaces. The status bar indicates when Rust is resampling the view. Dragging is a preview. **Apply values to [cell name]** records an exact decimal substitution in the primary notebook cell and preserves its authored formula. Undo restores the previous calculation. Switching documents or branches resets the preview values.

Drag to orbit and scroll to zoom. Arrow keys rotate, **+ / −** zoom, and **Home** resets the camera. The x and y rows set independent minimum / maximum bounds; either checkmark applies both rows atomically. The grid button toggles surface lines, colored x/y/z rulers and their numeric ticks. Ruler values use the original mathematical coordinates, including the unscaled z values. Labels follow the native camera while rotating, zooming, resizing or floating the panel; crowded or off-screen labels are suppressed. Applying formula, reference or assumption changes regenerates the selected surface automatically; uncommitted drafts do not change it.

Rust samples a bounded 65 × 65 grid and builds a shaded triangle mesh. The native wgpu surface renders behind a transparent control WebView; vertices, depth buffers and frames stay in Rust/GPU memory. Height is scaled to fit, with original z bounds displayed. Undefined samples and triangles adjacent to missing points are omitted; steep sampled jumps are also masked, which is a visualization heuristic rather than a proof of continuity. The display is a float64 approximation without an error guarantee. General implicit surfaces and parametric geometry are outside the current renderer. Camera and range are session view state; authored equations remain in the saved document.

## KOMYAKU integration

The neighboring KOMYAKU project uses the same `symbio-core` from its math panel for local computation. Authored LaTeX remains in KOMYAKU's Canonical/Yjs history; SEG and calculation results are derived data.

KOMYAKU's **↗ .symbio** exports the current source and its explicit assumptions. Open the resulting document in Symbio with:

```sh
cargo run --locked -p symbio-desktop -- --project /absolute/path/equation.symbio
```

KOMYAKU's **↙ .symbio** reads the selected equation from the active branch of a saved Symbio document into a reviewable LaTeX draft. Rust validates the file and converts Expression syntax when necessary. Referenced definitions are expanded into self-contained LaTeX for KOMYAKU; stored calculation results are not adopted. This integration exchanges individual equations; full document-history synchronization and `.komyaku` Archive import/export are outside its scope.

## Implementation boundaries

- SEG is an immutable, structurally shared DAG. Structural identity is distinct from mathematical equivalence.
- Notebook integers, rationals and ordinary finite decimal literals are exact. MathJSON decimal and exponent literals carry approximate trust. Arbitrary-precision floating point, complex numeric evaluation and certified interval arithmetic are unavailable.
- `sqrt(x^2)` simplifies to `abs(x)` for real `x`, to `x` for nonnegative or positive `x`, and to `−x` for nonpositive or negative `x`. It remains unchanged for complex or unspecified domains. `x/x` is not cancelled without a nonzero assumption.
- Rational-coefficient, single-variable polynomials up to degree 32 support expansion, differentiation and integration. Differentiation also covers selected elementary functions. The optional SymPy adapter factors rational polynomials and enables exact real solutions when all factors have degree one or two. See [CAS limits](docs/cas.md).
- Cell references and recalculation are local to the active branch. References must name existing cells. Dependency expansion is bounded by the graph, source and nesting limits; unused nodes are collected automatically or through the inspector. The 16,000-node limit still bounds live structure and individual operations.
- Results are `symbolic` or `approximate`. `conjecture` is a reserved data type. The release does not issue `verified` or `certified_numeric` results or claim formal proofs or certified numerical errors.
- `.symbio` v1 is readable JSON. SQLite containers, content-addressed data, complete event replay and branch merging remain future work. The audit retains 256 events; Undo stacks are not persisted.
- The optional AI Research dialog connects to OpenAI, Google Gemini or a loopback model server when you submit a question. It runs mathematical tool calls in the Rust kernel and shows the evidence alongside the model response. For real polynomial intersections, the local model extracts two curves and a domain. You can edit both curves or the domain, recalculate exact points offline, filter exact roots with intervals such as `(-1, 2/3]` or half-lines such as `[1/3, inf)`, and save the equation, assumptions and reproducible solve operation in a new branch. See [AI research setup](docs/ai-research.md).

[Architecture](docs/architecture.md) · [Math API](docs/math-api.md) · [Roadmap](docs/roadmap.md) · [Provenance](docs/provenance.md) · [Validation](docs/validation.md)

## Development checks

```sh
cargo test --locked --workspace
cargo clippy --locked -p symbio-core -p symbio-research -p symbio-cli -p symbio-desktop -p symbio-handwriting --all-targets -- -D warnings
python3 scripts/smoke-cli.py
python3 scripts/smoke-reproduction.py
python3 scripts/smoke-branch-comparison.py
python3 scripts/smoke-mathjson.py
python3 scripts/smoke-openmath.py
python3 scripts/smoke-math-keyboard.py
node --check apps/desktop/ui/app.js
node --check apps/desktop/ui/dock.js
node --test scripts/*.test.mjs
```

Serving `apps/desktop/ui` through a static server provides a **read-only** preview of sample data generated by Rust. The browser does not contain an alternative JavaScript calculation engine.

## Research calculation contract

**Substitute** accepts exact literals such as `2`, `0.1` and `1/3`; blank fields remain symbolic. For `z = x^2-y^2`, entering only `x=2` produces `z = 4-y^2`. **Numeric** with `x=2,y=3` produces `z ≈ -5` without error guarantees. Saved recipes replay after dependency changes. Definitions and linked references are typeset, model inputs are separated from explicit outputs, and unconfigured parameters display an Unspecified domain.

Read the [mathematical contract](docs/mathematical-contract.md) and [screenshot feedback review](docs/feedback-review.md). The runtime is the bounded Rust kernel, with an [optional local SymPy adapter](docs/cas.md) for exact rational univariate polynomial factorization. The optional `python3 scripts/smoke-research-contract.py` compares six cases with locally installed SymPy, which is not required for the Rust-only runtime.

## Compare research branches

Use the branch comparison icon beside the branch picker to open a read-only comparison window. The active branch is the left side; choose another branch on the right. Cells are matched by their stable document identity, including renames. Added/removed cells, definitions, resolved references, source notation, calculation recipes, results and evidence, errors, notes and explicit assumptions are compared separately. Unchanged cells are counted.

The window follows the active document and refreshes on applied edits. Unapplied drafts are excluded. Comparison does not check out a branch, alter Undo/Redo or save the document. Structural difference does not imply mathematical inequivalence; identical formulas with different recorded conditions remain visible as evidence changes. This release does not implement branch merging or full historical event replay.

CLI clients can send `{"method":"math.compare_branches","base":"main","target":"trial"}` to the existing JSONL `serve` endpoint. Missing branches and unknown request fields fail. Run `python3 scripts/smoke-branch-comparison.py` for the bounded end-to-end check.

## Reproduce a calculation

Open **Structure & history → Reproduction** to export the active branch as `.symbio-repro.json` or open a package for fresh source-based replay. The package contains sources, assumptions, references, exact/numeric recipes and expected evidence. Reports distinguish matching results, matching errors, differences and missing recipes. Replay is read-only; export never overwrites an existing file or changes the document save location.

```sh
cargo run --locked -p symbio-cli -- export-reproduction study.symbio study.symbio-repro.json
cargo run --locked -p symbio-cli -- verify-reproduction study.symbio-repro.json
```

Read the [reproduction contract](docs/reproduction.md). This is bounded current-branch replay, not formal proof or full historical event replay. Scalar floats are compared bit-for-bit, so cross-platform differences are reported rather than hidden.

## MathJSON expression exchange

**Structure & history → MathJSON** exports the selected definition with resolved references and explicit assumptions, or imports a supported expression into a new untitled document. It supports basic arithmetic, exact integers/rationals, elementary functions, equations, rectangular matrices, explicit derivatives/integrals and finite sums/products. Large integers remain exact. Approximate literals preserve trailing zeros and optional precision metadata, as in `{"num":"1.2300","precision":5}`.

```sh
cargo run --locked -p symbio-cli -- export-mathjson study.symbio expression.mathjson.json
cargo run --locked -p symbio-cli -- import-mathjson expression.mathjson.json new-study.symbio
```

Existing files are never overwritten. See the [supported subset and context envelope](docs/mathjson.md), [model example](examples/mathjson-model.json) and [matrix example](examples/mathjson-matrix.json). Full MathJSON compatibility remains unfinished; the bounded OpenMath XML subset is described below.

## Compare 3D surfaces

In **Graphs → 3D**, choose the primary cell, then use the layers icon to add up to three comparison cells from the current branch. Colored legend entries identify each cell; use their close buttons or uncheck a cell to remove it. The popover closes on Escape or an outside click.

Single surfaces use a continuous indigo–teal–sand elevation ramp, matte shading and subtle contours when the grid is visible. Supported GPUs use 4× multisampling for silhouettes, wire lines and rulers.

All surfaces use the same x/y ranges and one shared z scale, including constant planes at different heights. Each layer reports its own errors, valid/omitted samples and height extent; a failed layer does not hide valid ones. The footer shows valid/selected surface counts. Legend tooltips show per-layer extents and sampling information. Surfaces are opaque, so rotate the view or remove a layer to inspect occluded geometry.

Each surface starts with a **65×65 float64 grid** and can refine once to 129×129 based on sampled curvature or a mismatch at a cell probe. Steep edges and sharply curved interiors can trigger local subdivision. Peaks and troughs found inside a cell contribute to the shared height scale. Meshes, shared coordinate transforms and GPU buffers remain in Rust/wgpu. Only selections, camera/ranges and small layer/axis metadata cross the WebView bridge. Comparison selection is temporary and resets on document switches or Save As; it does not edit expressions or research history.

### Optional factorization

Configure an existing Python interpreter with SymPy in **Structure & history → CAS · SymPy**, then use `(·)(·)` in the selected notebook cell. Rust checks the expanded coefficient identity. Results remain Symbolic, and external replay requires explicit opt-in. See [scope, configuration and execution limits](docs/cas.md).

### Calculus exchange

MathJSON import/export also preserves explicit derivatives, definite/indefinite integrals, and finite sums/products as SEG operators. For example, importing `["Integrate", ["Power", "x", 2], ["Tuple", "x", 0, 2]]` displays the integral and computes `8/3` with the existing Rust kernel. Export retains the original integral and limits. See [supported forms and limits](docs/mathjson.md) and [an example](examples/calculus.mathjson.json).

### Reproduction environment comparison

The GUI and CLI compare the exporter’s OS and CPU target, pointer width, byte order, kernel version, numeric policy, compiler, selected build settings and SHA-256 digests of Cargo.lock and the kernel source. The source digest includes the embedded Python CAS worker. Installed Python and SymPy contents are outside its scope. Differences appear separately from mathematical replay. Older packages can omit all or part of this metadata.

### Local MCP tools

Run `symbio-cli mcp` for stateless Rust calculations and LaTeX previews over MCP stdio. Tools return structured SEG, MathML and mathematical evidence through published JSON Schemas. Add `--read-project /absolute/path/study.symbio` to grant read-only access to a saved branch. Add `--follow-saves` to refresh it after saves. Scratch calculations stay isolated from the notebook. See [setup, protocol and limits](docs/mcp.md).

### Higher-degree polynomial equations

Enter an equation in Expression or LaTeX mode and select **Count real roots** to count distinct roots in its current real domain. The Rust kernel handles rational polynomials up to degree 32, including irreducible cubic and higher-degree factors. For example, `(x-1)^4*x^2*(x+2)=0` has three distinct roots on `[-2, 1]` and one on `(-2, 1)`. Changing the domain recalculates the count. The same operation is available as `count_real_roots` through the CLI and MCP.

Select **Isolate real roots** to locate each root. For `x^3-3*x+1=0`, the notebook displays `(-2, -1) ∪ (0, 1) ∪ (1, 2)`. Each open interval contains exactly one root. A root encountered at an included endpoint or a subdivision point appears as a singleton such as `{0}`. Set **Max width** to a positive fraction or decimal such as `1/1000` or `0.001` to refine the intervals. Leaving it blank uses 1. The CLI and MCP accept the same operation as `isolate_real_roots` with an optional `max_width` string. The notebook retains the requested width for recalculation and replay.

With local SymPy configured, the equation action `x = ? · CAS` finds exact real roots when every rational factor has degree one or two (total degree ≤32). Rust checks the factor-product identity and solves every factor. Higher-degree residual factors reject the complete operation, so partial roots are never presented as all solutions. The original `x = ?` remains an offline quadratic solver. See [scope and evidence](docs/cas.md) and [an importable equation](examples/cas-polynomial.mathjson.json).

### OpenMath XML exchange

**Structure & history → OpenMath** exchanges exact expressions and explicit assumptions. Use `export-openmath PROJECT XML` or `import-openmath XML NEW_PROJECT` in the CLI. Both commands require a new destination.

- Bound derivatives, integrals, finite sums and products keep the authored operation and variable scope. See the [calculus example](examples/calculus.openmath.xml).
- Matrix and vector operations preserve operand order across OpenMath and MathJSON. Examples include transpose, inverse, matrix multiplication, dot and cross products, and Kronecker products. The Rust kernel checks shapes and reports singular inverses as domain errors. See the [transpose example](examples/transpose.openmath.xml).
- General function applications retain names, argument order and nesting. See the [OpenMath contract](docs/openmath.md) for the supported dictionaries and evaluation limits.

### Graph sampling and domain boundaries

A fully valid 65×65 surface grid refines once to 129×129 if a normalized second difference exceeds 0.02 or a cell probe differs from bilinear interpolation by more than 2% of the sampled height span, allowing for roundoff. Each cell is checked at its center, four edge midpoints and both triangle centroids. An undefined, nonfinite or out-of-range probe rejects the coarse face.

On the final grid, a triangle edge spanning at least 60% of the sampled height range triggers local refinement in a cell with four valid corners. Rust checks each steep boundary edge at its quarter points. A monotone rise spread across those intervals can be drawn through its sampled midpoint. The mesh and wireframe share these vertices. For example, the crossed wave $\cos(64\pi x)\cos(64\pi y)$ over `[0,2] × [0,2]` retains its peaks and troughs across the plot. An unresolved steep cell is left open and counted in the legend. For cells with gentle edges, the sampler compares the measured height at the diagonal midpoint and both triangle centroids with the planes that would be drawn. A discrepancy above 10% of the local corner span triggers eight triangles, subject to a floor of 0.001% of the lattice height span and a floating-point rounding guard. The outer edges stay aligned with neighboring cells. The sampler checks the new triangle centroids for domain holes before including the patch or its extrema. [Native comparison and measurements](docs/validation.md#2026-12-12-local-refinement-of-interior-surface-peaks)

Adjacent cells sample each shared edge once at its quarter points and midpoint. When an edge sample rises above or falls below both endpoints by more than the local tolerance, the mesh follows the sampled ridge through a local 4×4 subdivision. Neighboring faces and wire lines use the same boundary knots. Rust also compares the signs of denominator factors at the valid lattice corners and flags crossing cells for local recovery. This catches off-grid poles of either sign and supported even powers. [Ridge and pole comparison](docs/validation.md#shared-edge-ridges-and-off-grid-poles)

On the final lattice, rejected cells with a valid corner can be partially restored. Rust re-samples smaller tiles and checks the range of every supported denominator factor and domain boundary over each tile. Triangles and wires return only on the valid sides. Recovered heights contribute to the vertical scale. The legend distinguishes partially restored cells from wholly masked cells. If a boundary cannot be bounded, the rejected cell stays open. [Before and after on the native renderer](docs/validation.md#recovering-both-sides-of-a-pole)

For denominator factors such as `sin(k*(x-a))^2` and `cos(x-2*y)`, Rust checks whether the phase reaches a zero of the function anywhere in a cell or recovery tile. This catches pairs of poles even when all four corners have the same sign. The check supports polynomial phases through degree four and uses the current axis ranges and slider values. Very dense poles can leave gaps at the subdivision limit. Nested phases such as `sin(exp(x))` still rely on sampling. [Periodic pole measurements](docs/validation.md#periodic-poles-in-surface-plots)

For quadratic denominators, the renderer can detect an ellipse or an isolated zero entirely inside a triangle. It collects the coefficients of 1, x, y, x², xy and y² and completes the square with rational arithmetic. Expanded and squared forms therefore share a clipping mask, including for rotated ellipses. Surface heights still use float64. It checks the range on each face and wire, subdivides near the possible zero and preserves the regular interior of a ring. The legend counts locally clipped faces separately from wholly masked cells. [Enclosed pole measurements](docs/validation.md#enclosed-poles-and-isolated-zeros) · [Expanded and squared forms](docs/validation.md#expanded-quadratic-denominators)

For quartic denominators, including those with mixed terms, the renderer bounds the polynomial over each triangle and wire segment. Where the range can include zero it refines locally, preserving both sides of a small closed curve. The same range check covers cubic factors of a product. At the refinement or mesh budget limit, unresolved pieces stay open. Other nonlinear denominators rely on the sampling guards. [Quartic loop comparison](docs/validation.md#closed-quartic-poles)

Both 2D and 3D graphs display their typeset equation in a padded overlay. Nested fractions use their natural height. An equation wider or taller than the available card can scroll independently of the graph. [Narrow 2D graph](docs/screenshots/curve-nested-fractions.png)

### Elementary integration

Exact symbolic integration now also handles sin, cos and exp of rational affine arguments, such as `sin(2*x+1)` or `exp(x/3-1/2)`. The inverse chain-rule factor remains rational. Nonlinear arguments and unknown symbolic slopes remain unsupported; indefinite results retain the arbitrary-constant condition.

Elementary primitives also support exact rational constant factors and division by nonzero rational constants, for example `3*sin(2*x+1)` and `cos(3*x)/5`. Variable-dependent products/denominators are not covered by this rule.

Exact integration now handles a rational polynomial multiplied by `exp(a*x+b)` for rational `a != 0` and `b`, within the existing polynomial limits. For example, the definite integral of `x*exp(x)` from 0 to 1 is exactly 1. A rational coefficient recurrence constructs the primitive; general products and nonlinear exponential arguments remain unsupported.

Exact integration also handles rational polynomials multiplied by sin/cos of rational affine arguments. A bounded rational recurrence constructs the two coefficient polynomials; examples include `x*sin(2*x)` and `(x^2+1)*cos(-3*x+1)`. General trigonometric products and nonlinear arguments remain unsupported.

### Independent integral regression checks

Run `python3 scripts/check-integrals-sympy.py` using an existing Python environment with SymPy. The optional test builds the real CLI, imports 24 integrals into temporary projects, converts the saved primitive SEG to SymPy through an explicit operator allowlist and checks an exact zero derivative residual. It covers rational polynomial factors through degree three and rational affine sin/cos/exp arguments. No packages are installed and no open notebook or configured CAS runtime is modified. This is bounded independent regression evidence, not a full integration benchmark or formal proof.

### Handwritten formula input (local MVP)

Notebook's pen button opens a single-formula handwriting pad. A reusable Rust crate runs the optional CoMER ONNX encoder/decoder locally; MathLive edits the recognized LaTeX; explicit insertion uses the existing SEG parser and exact calculation flow. Recognition is a suggestion, never an automatic document edit. Three owned stroke fixtures and a native correction-to-calculation flow were exercised. See [setup, model provenance and limits](docs/handwriting.md) and the [reusable Rust API](crates/handwriting/README.md). Model weights and runtime libraries are optional local artifacts, not redistributed here.

Handwriting recognition now offers up to three typeset alternatives from bounded Rust beam search. Choosing a candidate updates the MathLive draft and Rust preview; only explicit insertion changes the notebook. Candidate ranking is not a calibrated correctness probability. SDK users can retain greedy decoding or call `recognize_candidates`; see [the recognition contract](crates/handwriting/README.md).

Use the stop icon (or Escape during recognition) to cancel a handwriting request. Cancellation is cooperative between native ONNX calls; late results are discarded, and the current strokes can be recognized again. Model loading is not cancelled by this control.

Handwritten cells save their strokes alongside the confirmed formula. Use the stroke icon on the cell to reopen the pad, then select **Update and calculate** to apply the changes to that cell.
