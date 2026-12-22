# Mathematical contract

Symbio is a reproducible derivation notebook with a bounded Rust symbolic kernel. It is not a complete Mathematica implementation. An optional local SymPy adapter supports exact rational univariate polynomial factorization, with independent Rust coefficient-identity checking. General CAS operations remain planned. See [the CAS contract](cas.md).

## Operations and evidence

- **Symbolic** reduces the expression using explicit assumptions. Parameter input fields do not implicitly change this operation.
- **Substitute** replaces selected free variables with exact integer, decimal or fraction literals, then reduces the result. Empty fields remain symbolic: substituting `x = 2` in `z = x^2-y^2` gives `z = 4-y^2`. Decimal `0.1` means the rational `1/10`. This is a Symbolic result, not a formal proof.
- **Numeric** requires finite numeric bindings for input parameters and returns float64 approximations without certified error bounds. For `z = f(x,y)`, `z` can remain the output label; `x=2,y=3` gives `z ≈ -5` for the example above. Instantiating a general equation is not a Boolean verification of that equation.

Exact substitution is applied before cancellation so singular inputs cannot disappear behind `x/x -> 1`. Unknown variables, zero denominators and explicit sign/nonzero assumption violations fail atomically. Dimensioned substitutions currently require unsupported quantity values and are rejected rather than losing their units. Reduce a derivative or indefinite integral before substituting its differentiation/integration variable; unsupported operator ordering is rejected.

Saved calculation recipes include exact bindings. Expression, reference and assumption edits replay dependent recipes; Undo/Redo and save/reload preserve them. History records operations and conditions, but does not provide a formal derivation certificate or a complete proof trace.

## Elementary integration

The kernel integrates a single variable power `x^n` directly for positive integer exponents through 256. Linearity allows sums with other supported integrands. The polynomial expansion and root-solving limits remain at degree 32.

The kernel integrates square roots and natural logarithms of a rational affine argument `a*x+b` with nonzero slope. For proper definite integrals, it checks the affine argument at both rational endpoints. The square root permits zero at an endpoint. The natural logarithm requires a positive argument at both ends. Symbolic bounds and improper logarithmic endpoints remain outside these rules.

## Domains and model roles

An unconfigured variable is **Unspecified**, with no implicit real or complex assumption. The UI lists unconfigured input parameters without silently adding assumptions. Under a real assumption `sqrt(x^2)` can become `abs(x)`; under a nonnegative assumption it can become `x`, and under a nonpositive assumption it can become `−x`. General complex expressions retain branch-sensitive forms when no supported rule applies.

Division by zero and `0^0` are domain errors. Numeric evaluation accepts finite values; there is no distinguished infinity object (`Infinity` is an ordinary identifier). Complex symbolic support is limited; analytic continuation, general branch cuts and complex numerical arithmetic are not certified.

For an explicit equation with a single symbol on the left absent from the right, the UI identifies that symbol as the model output. Thus `z = x^2-y^2` has inputs `x,y` and output `z`. This presentation metadata does not remove `z` from the equation's algebraic free symbols. Implicit and self-dependent equations are not given a false output role.

## Input interpretation

Expression mode requires explicit multiplication and treats `ab` as one identifier. In LaTeX mode plain `ab` is multiplication; `\mathit{ab}` denotes one identifier. General user-defined function calls are not implemented: plain LaTeX `f(x)` is multiplication, while supported built-ins use forms such as `\sin(x)` or `\sin{x}`. Ungrouped ambiguous function arguments can be rejected.

Integral syntax recognizes its differential and bound variable. Outside that syntax plain `dx` is multiplication in LaTeX mode. Subscripts name symbols; they do not implement tensor contraction. Source references remain explicit (`@a` or `\cell{a}`); rendered references use a dotted link. `a := expression` labels a notebook definition, not a general function declaration.

## Current limits and validation

The runtime uses exact rational arithmetic and a limited set of symbolic, matrix, integral and equation algorithms. Arbitrary precision floating point, interval arithmetic, general integration, tensor/noncommutative algebra, formal proof checking and scientific figure export remain future work. Engine errors are preferable to guessed results.

`cargo test -p symbio-core -p symbio-desktop --offline` includes regression tests for partial substitution, singularities, assumptions, references, recipe replay, equations and calculus ordering. `python3 scripts/smoke-research-contract.py` optionally checks six bounded cases against locally installed SymPy. This is not a general CAS benchmark, Rubi conformance result or validation of the advanced physics problems proposed in the feedback.

## Optional high-degree real polynomial solve

The native `count_real_roots` operation counts distinct real solutions of a univariate equation using a rational Sturm chain. At a finite endpoint it evaluates the signs immediately to the left or right according to the bracket. This includes repeated roots at closed endpoints exactly once. A nonzero restriction removes zero when applicable. An identity on a closed singleton contributes one root if the point is admissible. Identities with infinitely many solutions and complex-domain requests return an unsupported-operation error. The output is an exact integer with Symbolic trust.

The native `isolate_real_roots` operation uses the same Sturm chain and domain. It starts with a finite Cauchy bound, intersects it with the domain, then bisects using exact rational arithmetic. It returns ordered, disjoint open intervals bounded by the requested positive rational width (default 1) and exact singletons for roots found at included boundaries or split points. Each interval contains one distinct root, including when the root has even multiplicity. An excluded zero splits the domain. Once an interval contains one distinct root, refinement uses the sign of the square-free part, obtained from the polynomial and the last Sturm polynomial. This handles even multiplicity and roots at excluded endpoints. Separation and refinement share a budget of 1,024 bisections per calculation. An explicit request that exceeds this budget returns `root_isolation_limit` and preserves the previous calculation. If an edit triggers automatic recalculation and exceeds the budget, the cell keeps its edited definition and recipe, clears the obsolete result and records that error. The interval endpoints are exact and the result carries Symbolic trust.


Both sides use the polynomial extractor before cancellation of variable denominators. Limits include degree 32, 256 bits per expanded coefficient numerator or denominator, 8,192 expression visits and a 4,096-bit limit during polynomial division. A limit error discards the calculation.

The external `solve_polynomial` operation supports explicit rational univariate equations up to degree 32 only when their factorization has no factor above degree two. Rust independently checks the factor-product coefficient identity and uses its existing exact linear/quadratic solver on every factor. It rejects unsupported residual factors instead of returning a partial solution set. Real intervals retain exact rational bounds and independent endpoint inclusion. A half-line has one finite bound. Its infinite end is always open. A closed singleton is valid. Reversed bounds and empty intervals are rejected. For a quadratic root, Rust compares its radical with a shifted rational at each endpoint, including when both bounds round to the same float64. Numeric sampling checks the exact value represented by each float64 against the interval.

The offline and external-factor solvers both filter quadratic roots under strict and inclusive sign assumptions and nonzero restrictions using exact rational comparisons, including for irrational roots. See [CAS contract](cas.md).
