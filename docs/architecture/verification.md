# Independent verification direction

The existing laboratories may supply components of an independent dynamic reference machine. Integration is future work; they do not yet form a complete execution oracle.

```text
Cernic source
    |
Parser and typed IR
    |
    +-- Static semantic checker
    |
    +-- Independent dynamic reference machine
    |
Differential verification
```

For programs accepted by the static checker, the intended tested property is: **permitted executions exercised by the reference machine must not encounter modeled memory-safety or lifecycle violations**. Compare required observable results, effects and lifecycle traces as well. Later native execution can join that comparison for its supported subset. Bounds of the tested programs, targets and explored paths must be explicit.

## Independence

The reference machine must enforce applicable safety rules itself. It cannot treat the static checker's acceptance, loan conclusions or caller-provided trusted assumptions as its proof that an access or transition is safe. Existing `assume` APIs are useful bounded fixtures, but simply populating them with checker conclusions would make the comparison circular. Define and independently check the operational obligations before promoting such paths to oracle evidence.

Sharing parsing, type descriptions or target facts can reduce accidental disagreement, but shared bugs remain possible. Keep independent expected byte/layout fixtures, operation histories, negative tests and targeted counterexamples. A model and a compiler agreeing does not by itself establish that both follow the specification.

## Outcomes and limits

Distinguish modeled safety/lifecycle violations from ordinary application errors, expected absence, explicit panic/abort and experimental resource exhaustion. An application error may leave partial progress under a valid contract. An exhausted model budget is inconclusive for that execution, not a safety violation and not a passing verification result. A rejected source program is not a differential execution success.

Testing is not a formal soundness proof. It samples permitted executions and cannot establish all paths, all targets, foreign behavior or concurrency interleavings. The checker must still uphold its static contracts; the machine must not accept weakened language semantics merely to run more examples. Explicit panics follow the specified cleanup boundary rather than being mistaken for leaked ordinary owners.

Use named source fixtures once source execution exists. Preserve useful current generated/exhaustive tests without counting input cases as test functions or reruns as new coverage. Keep an ordinary regression test for each defect. The prior numbered scenarios and acceptance inventories remain historical evidence preserved separately in the original development workspace, outside this repository, not new administrative gates.

## Immutable static evidence

Static-storage tests combine source acceptance/rejection, independently constructed
malformed module IR, native object inspection and execution. The object tests compare
explicit expected byte sequences and inspect private symbols, alignment, relocations
and non-writable flags; linked-image tests also execute loads through static references.
This distinguishes persistent data emission from constant folding or stack materialization.
Typed initializer graphs cannot carry compiler-process addresses or evaluator handles.

Executable-level nesting and resource fixtures run in development debug/release and
MSRV test profiles. Controlled rejections require exit status 1 and the intended diagnostic;
a compiler crash is never accepted as rejection. Windows evidence does not substitute
for Linux execution or the separate hosted CI and independent approval gates.

## Runtime indexing evidence

`tests/runtime_indexing.rs` exercises actual compiler processes for acceptance and controlled
rejection, plus native full-width loads, failed bounds checks, retained destinations and coherent
storage. `tests/runtime_indexing_ir.rs` mutates independent raw access plans, operands, permissions,
bounds evidence and CFG state. Native trace tests observe index/RHS order and destructor payloads;
checking only final array contents would not establish exactly-once execution.

The executable stack fixtures include 60 recursively nested runtime indices, mixed nominal/array
paths and ordinary calls. Existing zero-count validation-arm, cleanup-budget and earlier stack
regressions remain mandatory. These tests are finite evidence, not a universal resource or safety proof.

## Integer conversion evidence

`tests/integer_conversions.rs` checks all 64 ordered integer pairs under three policies
in required evaluation and native execution against independent mathematical values.
Native comparisons use full widths before small return statuses. Every i8/u8/i16/u16
source value is checked against a separate bit-mask oracle across all destinations
and policies: 3,158,016 helper cases, not additional test functions. Runtime rejection
requires the intended Cernic diagnostic and established platform panic status.

`tests/integer_ir.rs` mutates operand identities, destination/result types, constants,
static initializers and widening at the independent boundary. `tests/integer_native.rs`
checks explicit object bytes, alignment, relocations, narrow writes with adjacent
sentinels, and aggregate/pointer conventions. A native destructor trace observes
exactly-once conversion operands, ordering, skipped operands, abort-only failures
and narrow receiver payloads. Executable nesting fixtures run with actual debug,
release and MSRV compilers; invalid fixtures require diagnostic rejection/status 1.
Existing ownership, stack, indexing and cleanup-budget regressions remain required.
Shared metadata is an engineering choice, not an independent correctness proof.
