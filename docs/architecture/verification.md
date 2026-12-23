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

## Shift and literal evidence

`tests/bitwise_shifts.rs` covers all 64 left/count type pairs and both operators in
required and native execution. A separate arithmetic oracle uses modular multiplication
and Euclidean division. All i8/u8/i16/u16 values and valid counts are enumerated against
the implementation helper (4,202,496 cases); this is not exhaustive native execution.
Full-width native comparisons cover every valid 32/64-bit count for boundary/pattern
values before returning a small process status. Invalid counts include negative minima,
width boundaries and full-width maxima; tests require the intended panic diagnostic
and platform status, not merely a failing process.

`tests/integer_literals.rs` checks source spelling/spans, malformed complete candidates,
each radix at every integer range, signed minima, contextual/default typing and long
zero/separator sequences. `tests/shift_ir.rs` rejects noninteger, missing, undefined,
cross-block and incorrectly typed operands/results and exercises destination inspection
exhaustion. `tests/shift_native.rs` independently specifies object bytes, alignment,
read-only designation and relocations, then executes static-reference loads.

Native destructor traces observe left/count order, failures, exactly-once execution
and narrow receiver values. Budget tests cover static/executed visits, raw shifts in
zero-count validation arms and compilation-wide exhaustion. Actual CLI fixtures combine
shifts with long projection paths, defaults/statics, repetition, calls, runtime indexing
and lexical nesting; rejected boundaries require diagnostic status 1. Existing stack,
ownership, conversion, static and cleanup-budget regressions remain mandatory. The same
fixtures run under development debug/release and MSRV configurations; finite passing
regressions do not constitute a universal stack, resource or soundness proof.

## Nominal enum evidence

`tests/nominal_enums.rs` exercises declaration identity, construction, non-Copy
inspection, explicit transfer, borrowing, exact static contracts, required values,
defaults and repetition. A separately specified three-variant pair matrix checks
all nine ordered pairs for both Copy choices, equality symmetry and inequality
complement in native execution. Counters and destructor traces establish operand
order, exactly-once evaluation, pre-RHS capture, cleanup and bounds-failure precedence.

`tests/enum_ir.rs` contains hand-built valid and malformed IR for construction,
private observations, nominal mismatch, fabrication, unavailable values, duplicate
consumption, initialization, descriptor validity, aggregate/static substitution and
variant bounds. It also mutates checked IR for integration cases; that is distinct
from an independent reference-machine oracle. `tests/enum_native.rs` independently
specifies mixed-width object bytes, enum offsets/alignment, array strides, padding,
read-only sections and relocations, then executes full-width and enum-reference reads.

`tests/enum_limits.rs` drives real compiler executables for exact variant boundaries,
materialization/component/instruction limits, padded static storage at 1 MiB, and
combined enum paths, calls, defaults, repetition, runtime indexing and lexical scopes.
The same fixtures run in development debug/release and MSRV tests. Existing stack,
cleanup-expansion, checked-destination and native panic regressions remain mandatory.
The standalone smoke inventory includes `nominal_enums` and totals 30 examples.
Passing finite regressions is not a general soundness, stack or resource proof;
hosted verification remains a separate gate.

Local Windows verification for v0.21 passed production formatting, strict Clippy and
all 504 tests under Rust 1.99.1 debug/release and Rust 1.97.0 debug. The 37 added test
functions comprise 17 source/CLI, seven independent IR, three native representation,
six resource/stack, two cleanup traces and two internal accounting/encoding tests.
The unchanged laboratory passed formatting, strict Clippy and all 170 tests per
profile. All 30 Windows smoke examples passed; the enum and exact README examples
returned 42. Linux smoke syntax passed, but local WSL lacks Rust/Cargo and `cc`, so
Linux native execution and hosted v0.21 CI are not claimed. The parser stack regression
and discarded enum-result correction are recorded in the compiler notes and retained
regressions; release approval still requires independent review and hosted verification.

## Payload enum and match evidence

`tests/payload_enums.rs` covers positional/named construction, written evaluation
order, type-wide capabilities, whole-owner operations, static references and both
match modes. Required matches exercise conservative dependencies in unselected arms,
selective arithmetic failures, nested lexical bindings, bound indices/counts and
canonical numeric return paths. Native fixtures retain non-Copy owner independence
and capture Copy bindings before arm-body replacement. Zero-count repetition keeps
match consumption nonexecuting while retaining static initialization checks.

`tests/payload_ir.rs` includes a hand-built capture/dispatch/consuming-binding CFG
with a valid counterpart and malformed selection identities, fabrication, duplicate
binding, unavailable construction operands and a stale loop edge. Additional mutated
source-generated IR exercises strict prelude adjacency, wrong variants, unreachable
predecessors, unauthorized consuming sources, incomplete decomposition, duplicate
destinations, initialization and active static initializer structure. Rejections go
through both the independent validator and `ValidatedProgram::new`; a panic is not a
successful rejection. Independently authored type metadata accepts exactly 16384
payload fields and rejects 16385, isolating this cap from source formation budgets.

`tests/payload_native.rs` specifies tagged-union bytes independently of the layout
helper, including mixed-width fields, nested unions, array strides and outer padding.
Object inspection checks private static symbols, alignment, read-only designation
and relocations. Full-width predicates execute through static references before
returning small process statuses. Separate fixtures cover Unit, empty arrays,
nested enum transport and enum-containing aggregate arguments/results.

Native destructor traces distinguish active dispatch, complete transfer, named
binding declaration order, outgoing result survival, readonly ignored payloads,
zero-sized destruction obligations, index/call execution counts and abort-only
construction/replacement failure. These inspect ordered events, not only return codes.

Actual CLI regressions combine 24 nominal layers, defaults/statics, required/runtime
matching and 12 nested calls. Required matches reach 63 nested levels; a function
body consumes another parser level, so runtime matches reach 62. The next level
receives the existing nesting diagnostic and status 1. The 62-call and existing
60-index regressions remain unchanged. Selection metadata accepts 63 matches over
4096 variants and rejects 64; all-alternative cleanup expansion has accepted and
rejected source counterparts. An internal checked-counter test verifies exact
capacity, overflow and unchanged state after rejected charges. Some new transport
caps are dominated by existing type-component/subobject limits.

The standalone smoke inventory adds `payload_enums` and totals 31 examples. Finite
tests do not establish universal stack safety, ownership soundness or total compiler
time/memory bounds. Hosted verification and independent approval remain separate gates.

Local Windows verification for v0.22 passed production formatting, strict Clippy
and all 546 tests under Rust 1.99.1 debug/release and Rust 1.97.0 debug. The 42 new
test functions comprise 24 source/CLI, ten independent IR, three native representation,
four cleanup traces and one internal accounting test. The raw-IR suite includes 21
explicit malformed cases, checked at both validation entry points. The unchanged
laboratory passed formatting, strict Clippy and 170 tests per profile.
All 31 standalone Windows native smoke examples passed, including `payload_enums`
with exit status 42; the CLI reports `cernic 0.22.0`.

Additional external executable probes combine 64 nested payload enum types, cached
constants, immutable static encoding and by-value match forwarding. Development
debug, release and MSRV debug each pass `check`, `ir` and native execution (42);
65 layers reject with the existing depth diagnostic and status 1. These supplement
the persistent combined-nesting fixtures. The exact README example and payload
example pass all four inspection commands and return 42. Local WSL has Bash but no
Rust/Cargo or `cc`; LF-normalized Linux smoke syntax passes, while Linux native and
hosted v0.22 execution remain unverified locally.


### Match-valued assignment regression coverage

The independent review exposed an incorrect rejection when match-arm cleanup
crossed an enclosing assignment's destination protection. Focused regressions now
exercise local, primitive field, borrowed and indexed destinations, whole Copy and
non-Copy replacements, conditional occupancy, nested matches and loop reentry.
The runtime-index fixture changes the index during RHS evaluation and verifies the
original captured destination. Rejection counterparts check protected movement,
exclusive calls, descriptor invalidation, dynamic-region conflicts and deferred
enum-subobject/reference replacement with specific diagnostics.

`tests/match_assignment_ir.rs` independently constructs protection CFGs without
source lowering. Both validation entry points check child exits, establishment
scope escape, premature/mismatched/duplicate writes, owner/descriptor invalidation,
joins, balanced and stale loop obligations, function abandonment and structurally
malformed unreachable instructions. Native traces separately establish RHS result
construction, selected-arm cleanup, old-value cleanup, installation observation and
final destruction, plus aborts during RHS evaluation, arm cleanup and old cleanup.
An internal counter test checks exact capacity and arithmetic overflow. CLI tests
reach the existing 62-level runtime match boundary in an assignment RHS, reject the
next level and preserve zero-count initializer nonexecution. These are finite
regressions, not a proof of soundness or universal stack safety.

### Advanced matching and payload-reference evidence

`tests/advanced_matching.rs` covers nested products, all eight integer domains,
guards, alternatives with different binding paths, complete consuming patterns,
payload-reference permissions, forwarding and escape rejection. A nine-value enum
product truth table specifies selection independently; eight populated cases are
also required constants. Full-width predicates run before small process statuses.
Static-reference tests combine narrow fields, u64 maximum, i64 minimum, Unit and
nested arrays. Existing object and linked-data layout regressions remain unchanged.

Internal pattern tests compare symbolic coverage with all 512 subsets of nine
patterns over the four `[bool;2]` values, and exercise five interval properties for
each of eight integer widths. These finite oracles do not enumerate integer domains.
The counter test accepts exactly 262144 units and checks the next charge and
arithmetic overflow without changing the counter. A three-way Boolean product is
accepted; an 18-component alternative product receives a controlled work diagnostic.

`tests/advanced_ir.rs` includes a protocol authored without source lowering, four
valid protocol counterparts and 35 malformed cases through both validation entry
points. They exercise capture identity, structural predecessor sets, stale backedges,
guard commitment, complete hidden-owner transfer, exact payload permissions, lexical
escape, invalid type metadata and bounded candidate expansion. No panic counts as
successful rejection. Existing enum selection and destination-protection IR tests
remain applicable.

The corrective pending-capture regression checks the original invalid owner move
through a reference in true and false guards, retained descriptor ancestry and a
false-guard continuation. Guarded IR counterparts reject movement and destruction
of the owner, ancestor descriptor and immediate descriptor, plus destruction of
either possible owner at a CFG join, through both validation entry points. A
separate fully hand-authored guarded CFG rejects ancestor termination while its
valid false-guard continuation remains accepted. Valid
source counterparts retain unrelated
guard effects and shared reborrowing. The native reference-capture trace expects
`1,2,9,42,7`: one scrutinee construction, permitted guard effect, guard temporary
cleanup, next-arm observation and final owner cleanup.

Six new trace tests execute seven native cases. Independent expected sequences cover
depth-first hidden ownership (`5,4,2,1,42,3`), selected-alternative cleanup
(`2,3,42,4,1`), both guard outcomes (`9,42,1`), guard cleanup abort (`9`) and captured
index order (`1,2,42,1`). Existing panic status/diagnostic assertions are retained.
The executable nesting regression checks 62 runtime matches and 63 required matches,
executes both, and requires controlled parser rejection beyond the runtime boundary.
The old call/index, aggregate, assignment and zero-count regressions remain enabled.

The standalone inventory adds `advanced_matching`, for 32 examples. The approved
example uses the existing `unit` return type spelling; `()` remains its value syntax.
The laboratory, CI matrix, permanent Linux crash containment and concurrency settings
are unchanged. Local Windows results and external probe evidence are reported with
the implementation snapshot; hosted verification remains a separate release gate.
