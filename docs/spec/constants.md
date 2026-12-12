# Constants and static storage

Accepted CONST-001 and the explicit absent-default refinement RC-013. Required evaluation is distinct from optional optimizer folding. Neither optimizer success nor the host machine determines source legality.

## Required evaluation

Separate static validity, operation eligibility and successful evaluation. Required contexts include constant declarations, fixed-array lengths/repetition counts, enum discriminants, explicit aggregate defaults, immutable static initializers and simple compile-time Boolean assertions. Integer generic arguments and standalone constant blocks are intended; layout/alignment queries need their established representation contracts. Each context imposes type/range requirements and ordinary visibility/initialization rules.

The initial subset includes literals, constant dependencies, grouping, built-in arithmetic/bitwise/comparison/Boolean operations, approved numeric conversions, eligible aggregate construction, built-in projections, checked fixed-array indexing and conditionals. Simple exhaustive match and Optional fallback are early directions. Arbitrary user calls/operators, raw dereference, resource acquisition and general heap ownership are not initially eligible.

All branches must be statically valid and eligible, but only selected operations execute. An unselected division by zero does not fail evaluation; an ineligible operation is not excused by that branch. Verify non-generic required constants even in unused code. Ordinary unreachable runtime expressions are not automatically required constants, and conservative semantic ownership analysis is allowed initially. Preserve [typed numeric and adaptation semantics](compatibility.md), including intermediate precision, source evaluation order and failures before destination widening. Evaluation panic is a compilation diagnostic, not compiler-process abort; eligible Error/Absent values are ordinary results.

Value dependencies conservatively include unselected branches. Reject value cycles and unresolved layout/type-formation cycles; distinguish eligibility, computation, context, dependency and resource failures. Address cycles differ from value cycles but symbolic cyclic graphs remain deferred initially. Simple required Boolean assertions fail compilation on false.

## Materialization and static identity

A constant is a typed value, not persistent storage. Materialization is compiler-verified and independent of Copy: repeated materialization can create fresh eligible non-Copy aggregates without duplicating an existing owner. Initial eligibility is structural and type-wide, including all enum payloads. It covers primitives, Unit, eligible compounds, static text and valid immutable static references; excludes runtime resources, heap owners, custom destruction, exclusive permissions and interior mutability. Raw pointers and capturing closures remain deferred; symbolic function references are intended.

Do not move directly from a constant declaration or mutably borrow it. Read-only borrowing materializes an ordinary temporary, with [normal temporary boundaries](execution.md#cleanup-regions); there is no automatic static promotion. A temporary text descriptor can carry static byte dependencies without its own storage becoming static. Evaluator-local references must not escape into executable references.

Immutable runtime bindings remain ordinary scoped owners/descriptors. Immutable statics have persistent semantic storage identity and constant eligible initializers, with no consuming extraction, implicit runtime constructor or custom shutdown destructor. Symbolic references to valid immutable statics resolve through code generation/linking/loading, never host addresses. Literal address identity/sections are not guaranteed. Static value reads, cyclic symbolic graphs, mutable statics and lazy initialization remain deferred or dependent on concurrency work. Static lifetime is not a thread-safety proof.

## Defaults

Defaults are explicit; ordinary defaults follow materialization eligibility. Additionally, an explicit **absent Optional field default** is allowed for a well-formed Optional even if its payload cannot be constant-materialized. It constructs fresh absence with no payload, hidden allocation, resource acquisition or arbitrary runtime initializer, participating in ordinary aggregate construction/cleanup. An explicit field initializer replaces the default. This does **not** permit a named constant of an otherwise ineligible Optional type or general active-variant-only materialization. Runtime/field-dependent defaults remain deferred; privacy restrictions still apply.

## Intended evaluator expansion

Explicit verified dual runtime/compile-time functions are intended, initially directly resolved calls and supported built-ins. Eligibility is transitive and an exported callable capability, not an ABI. Local computation/mutation, bounded loops/recursion, callable-local propagation and ordinary cleanup may expand the subset. Eligibility guarantees neither success nor termination. Arbitrary indirect/erased calls and general heap ownership remain deferred.

Evaluation is target-aware and excludes ambient I/O, time, randomness, undeclared environment dependencies, arbitrary foreign execution and runtime global mutation. Explicit build inputs are separate. Bound work, recursion, memory, aggregate size, total evaluation and diagnostic growth. Distinguish semantic budgets from practical implementation limits; cache hits must not bypass semantic budgets. Exhaustion is not an application Result.

Typed integer arguments use evaluated value/type identity; direct parameters and concrete expressions are intended, not arbitrary symbolic generic algebra or float/reference/aggregate parameters. Track public constant/callable dependencies across modules. Caching must account for typed inputs, target, callable revision, instantiation, dependency graph, numeric/evaluator semantics and symbolic identity. No fixed evaluator or backend is mandated.
