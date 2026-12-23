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

## Implemented required evaluation (v0.13)

The compiler implements the required subset for `[T; expression]`, `place[expression]` and indexed `from parameter[expression]` paths. These use the existing expression parser, precedence and source spans. A shared evaluator accepts integer/Boolean literals, grouping, unary `-`/`!`, arithmetic `+ - * / %`, equality/comparisons and `&&`/`||`. Runtime binding names, calls, borrowing, dereferencing, movement, aggregate construction/projection and binding-dependent `.len` are ineligible, even in skipped logical operands. Version 0.14 adds the named constants, assertions and non-shift bitwise operations below; v0.15 adds eligible aggregate construction, projections and repetition. Version 0.19 adds explicit integer policy conversions; v0.20 adds checked-count shifts and extended integer literals. Constant functions, general casts and broader queries remain future capabilities; this implementation boundary does not narrow the accepted contract above.

All three integer contexts supply **no expected integer type**. Ordinary literal defaulting therefore gives expressions containing only unconstrained integer literals `i32`; no implicit `u64` context or promotion is introduced. Named constants introduced in v0.14 contribute their established declared types. The evaluator represents all eight fixed-width integer types and `bool` distinctly; direct typed fixtures cover wider/unsigned values and lossless adaptation, now also expressible through named constants. Operators validate their exact intermediate types before any widening. Checked fixed-width overflow/underflow, zero divisors, signed minimum negation and minimum / -1 fail through source diagnostics. Minimum % -1 is zero; signed division truncates toward zero and remainder follows its sign rule. Negative intermediate values are valid, for example `(2 - 4) + 6`. Final values must be integers, nonnegative and representable internally; array expansion limits and per-step index bounds are then checked. Boolean results are rejected, never converted to integers.

Both logical operands receive eligibility and type checking; only the selected operand executes. Thus `false && (1 / 0 == 0)` evaluates successfully to false (then fails the integer-context requirement), but an unsupported call or invalid operand type remains a static error. Required expressions are checked in unused declarations and unreachable source. Ordinary `let x: i32 = 1 / 0;` remains valid to compile and panics if executed; this milestone adds no optional runtime folding.

Practical resource limits are 128 AST levels, 4096 nodes per required expression, 4096 executed expression visits, and 262144 cumulative work units per compilation. Each complete static eligibility visit and each executed evaluation visit consumes one work unit; skipped branches still consume static work. Each written occurrence is charged independently, before canonical type interning. Parsing additionally limits cumulative required-expression nodes to 262144 and combined recursive expression/statement/type nesting to 64. AST depth checks include flat and mixed operator chains, so formatting and destruction receive bounded trees. Actual Windows CLI tests demonstrated stack exhaustion with separate recursion limits; the combined 64-level guard is a compiler implementation limit, not a semantic restriction. Budget exhaustion is a diagnostic, not an application result. There is no runtime environment, host pointer, ambient input or host-width arithmetic in primitive evaluation; internal size conversion is checked on both supported 64-bit targets.

Evaluated lengths canonicalize by element type and numeric length; evaluated indices become typed numeric path steps. Equivalent expressions therefore have identical type, alias, destination-protection and return-origin identity. Zero lengths do not erase recursive dependencies or relax element Copy eligibility. Existing aggregate graph, layout, expansion, path-depth, Copy, whole-owner occupancy and recursive cleanup rules remain in force. Named `.len` retains its existing type-only behavior and descriptor-state restrictions; it is not yet an eligible required constant expression. No runtime length/index evaluation, bounds checks or metadata are introduced.

## Named primitive constants and assertions (v0.14)

Each module declaration has a stable compilation-local identity and an explicit supported primitive type. Initializers receive their declared type as context, with ordinary checked intermediate arithmetic and permitted final widening. Named references retain established types; value magnitude never authorizes narrowing. Every initializer, including unused declarations, must be eligible and evaluate successfully. Required lengths/indices still supply no expected integer type, but can now obtain any supported integer result from named constants before nonnegative, representability, shape and bounds checks.

All constant identities and declared types are collected before conservative dependency discovery. Every initializer branch contributes dependencies, even when its execution will be skipped. Direct, indirect, forward and unused cycles reject before initializer evaluation. Unknown names and function identities are rejected. A deterministic iterative graph traversal produces dependency order; each initializer is evaluated once and its typed value cached. References consume that cached value without AST expansion or recursive reevaluation. Static eligibility/type checking still visits both logical operands, while execution visits only the selected branch. Thus `const SAFE: bool = false && (1 / 0 == 0);` succeeds but skipped calls, bad types, unresolved names and dependency cycles do not.

Module assertions use the same engine and lexical module names, including forward constants. They require `bool` (no truthiness); true succeeds and false emits a source diagnostic. They run independently of function reachability and generate no runtime instructions. Ordinary primitive constant uses materialize existing typed IR constants, with no declaration storage, initialization, places, ownership or cleanup state. This primitive-only implementation does not impose Copy as a permanent materialization prerequisite. Shared borrowing from a declaration remains deferred pending the accepted temporary lifetime/cleanup support.

All v0.13 limits above remain. Named initializers and assertions count toward the same required parsing and evaluation budgets. The dependency graph permits **4096 declarations and 16384 written reference edges**, counting repeated references separately. These practical bounds align the node cap with existing aggregate/required-expression budgets and bound graph memory and iterative stack depth; they are not language semantics. Dependency depth cannot exceed the declaration count. Every declaration collection, graph root attempt, edge discovery and DFS edge/completion step charges one unit to the shared 262144-work budget. Complete initializer eligibility visits during discovery are also charged, followed by the ordinary complete static and selective executed visits during its single evaluation. For an acyclic graph this adds `3 * declarations + 2 * edges` graph units, plus discovery/evaluation expression visits. Assertions and other required contexts charge their own complete static and selected executed visits; cached references each cost a static visit and, if selected, an executed visit. No per-declaration reset or cache exemption exists. Repeated references and shared diamonds remain bounded, counters use checked increments, and exhaustion is a compilation diagnostic. There is no persistent cross-compilation cache.

## Aggregate constant materialization (v0.15)

The implementation now supports primitives, Unit (`()`), eligible nominal structs and fixed arrays, recursively. A separately derived materialization capability requires eligible children and no custom destructor. It is independent of Copy: ordinary non-Copy structs may be constant-materializable, while reading an existing non-Copy owner still requires movement. A zero-length array retains its element's eligibility requirements, even though it has no element cleanup. Destructor associations are established before eligibility. References remain unsupported in constant values.

Nominal identities are collected independently of complete shapes. A deterministic iterative dependency graph connects constant evaluations and nominal shape formation through their actual annotation, array-length, constructor and value prerequisites. Complete initializer trees contribute dependencies, including skipped logical operands and zero-count repetition initializers. Value cycles, mixed type/value cycles and recursive by-value types reject without speculative evaluation. Each declaration evaluates once; shapes and values needed by unrelated types can resolve before those types are complete.

Immutable typed aggregate nodes retain canonical types and child values. Compiler-internal handles share cached data without sharing runtime storage. Construction checks complete fields/elements, exact nominal/array identity and approved field/element widening. Projections select typed children without requiring Copy. Required indices and repetition counts are prepared as their own required integer contexts, including static bounds checking in skipped branches; ordinary selected initializer arithmetic still follows short-circuit/nonexecution rules. Aggregate equality and implicit container conversions remain unsupported.

Each ordinary named constant or constant-rooted projection materializes a fresh value, using existing primitive and aggregate construction IR. Only the selected projected value is constructed. This creates no global owner, declaration initialization, runtime lookup, static promotion or declaration cleanup. Materialized locals enter ordinary ownership, borrowing, replacement and cleanup. Eligible non-Copy values can be materialized repeatedly without making their runtime owners Copy.

Repetition is separately Copy-based: evaluate once for positive counts and never for zero; still type-check at zero and retain all required eligibility/dependency obligations. Calls may appear in ordinary repetition initializers, but required constant calls remain ineligible. Shared borrowing directly from constants, general temporary projections/borrowing, runtime/field-dependent defaults, aggregate equality, partial ownership and dynamic indexing remain deferred.

### Aggregate resource accounting

All v0.14 parser, expression, evaluation, declaration and written-reference limits remain, including 512 nodes per ordinary expression, 4096 nodes/visits per required expression, AST depth 128 and combined parser nesting 64. The dependency graph has at most 4096 constant nodes and 4096 nominal shape nodes; canonical aggregate type tables separately retain their 4096-entry cap. There are at most 16384 written constant-reference prerequisite edges and 32768 total mixed prerequisite edges. Each collection/root/completion and each edge discovery/traversal charges the shared 262144 required-work budget. Complete discovery/static expression visits and selected execution visits remain charged. Nested required indices/counts additionally pay their own complete static and executed visits; cached values are not reevaluated.

Additional cumulative limits per compilation are:

| Resource | Limit and units |
|---|---|
| Type formation work | 262144; each graph refresh charges all type entries and nominal field entries; each array interning lookup charges existing array entries plus one |
| Stored aggregate values | 262144; each aggregate node plus its immediate child slots |
| Expanded aggregate construction | 262144; recursive subobjects, including the root, for every evaluated aggregate construction |
| Expanded declared constant values | 262144; expanded result subobjects for every declaration, including cached aliases and primitive/Unit results |
| Runtime materialization/repetition | 65536; expanded subobjects per checked named/projected materialization and per repetition result |
| Generated IR | 262144 generated instructions across the compilation: raw emissions (including scope entries, stores/effects and validation-only arms) plus reserved cleanup emissions |

Counters use checked arithmetic. Aggregate graph validation precedes expansion and retains depth 64, 1024 primitive components (including Unit), 4096 subobjects per type, 65536 total validated subobjects, 1048576 layout bytes and projection depth 64. Array length is at most 4095 before tighter shape limits apply. Sharing reduces physical storage but does not exempt declared values, containing constructions or runtime uses from expanded accounting. These are practical compiler limits, not permanent language semantics. Multiple limits may intersect before a particular individual maximum is reached.

The mixed-edge cap allows both value and nominal prerequisites while bounding the iterative graph's adjacency storage. The 262144-unit value/type budgets align with the existing required-work budget; separate counters prevent sharing or a cheap evaluation from hiding expensive storage or shape work. The lower 65536 runtime expansion budget bounds construction and downstream ownership work. The 262144 emitted-instruction cap also covers ordinary initializer CFG work that is not proportional to aggregate size. These conservative limits were selected for predictable implementation cost, not as promised language capacities.

The instruction counter measures generated emission work, shared across all functions and raw lowering/cleanup phases. Each raw instruction is charged before appending. Cleanup reserves each additional `Cleanup` or `CleanupIf` instruction, using converged binding facts and the same selection predicate as elaboration, before allocating the function's expanded instruction lists. Source `check` performs the same reservation. Exhaustion stops compilation with a source-located generated-IR resource diagnostic; partial elaboration cannot reach native generation.

Transferring an existing instruction between phases does not charge it again. Replacing a `Store` kind with `Initialize` or `Replace` retains its original charge. No instruction is currently removed by these phases; charges would not be refunded for removal. Validation-only arms count even though they never execute. Thus final retained instructions cannot exceed the cap. Terminators are not ordinary instructions and are excluded: lowering creates a bounded number of blocks/terminators per source control-flow or expression node (including three blocks per zero-count repetition), with at most one terminator per block. Cleanup creates neither blocks nor terminators. No separate CFG limit is introduced. This instruction metric is not a universal execution-time or memory bound for compiler analyses.


## Explicit aggregate defaults (v0.16)

The provisional field syntax is `name: Type = required_expression` in ordinary and
`copy struct` declarations. An explicit type is mandatory. The declared field type
supplies literal context and approved widening; established intermediate operation
types remain unchanged. Every declared default must be eligible and evaluate
successfully, even in an unused type or when every construction overrides it.
Skipped branches remain statically checked; required execution still short-circuits.

Names resolve in the declaration's module context, including forward constants.
Fields do not introduce value bindings, and defaults cannot capture `self`, other
fields or construction-site locals. Different nominal fields have distinct default
identities even when their names coincide. Each default is evaluated once and cached
as a typed value in the same immutable arena as named constants.

Eligibility applies to the **field type**, independently of Copy and the enclosing
struct. Eligible non-Copy structs, arrays and Unit are supported. A runtime owner
with custom destruction may have eligible defaulted fields; it retains ordinary
cleanup obligations and remains ineligible as a named constant. A default field's
own custom destruction, recursively including zero-length arrays, is excluded.
The accepted absent-Optional exception above remains unchanged; Optional types and
absence syntax are not implemented.

Constructions may omit only explicitly defaulted fields. Explicit initializers
replace those defaults entirely at the use site, without suppressing declaration
validation. No implicit primitive/Unit initialization or recursive defaulting of a
field's type is introduced. Missing required, duplicate, unknown or incompatible
fields still reject. Existing visibility obligations remain; this subset adds no
visibility syntax.

In both required and ordinary construction, explicit initializers are processed in
written order. Omitted fields are then completed in declaration order from cached
typed values, before assembling the complete aggregate in canonical field order.
Every ordinary completion independently materializes its selected default. It creates
no declaration owner, global storage or runtime lookup, and does not copy an existing
non-Copy owner. The resulting runtime fields use ordinary movement, loans, replacement
and cleanup. Defaults work in local initialization, assignment, arguments, returns,
nested construction and array elements. Required constructions also support defaults
in constants, projections, lengths, indices, borrowed-return contracts, assertions
and repetition; repetition still requires Copy at every count.

Nominal shape formation and default evaluation are separate prerequisite nodes.
A construction depends on a default only for an omitted field. Consequently
`struct Config { port: u32 = STANDARD.port } const STANDARD: Config = Config { port: 8080 };`
is acyclic; replacing its explicit construction with `Config {}` creates a genuine
cycle. Discovery includes constructions in skipped Boolean operands and zero-count
initializers. All default declarations are graph roots, so overrides never hide an
invalid unused default. Deterministic iterative traversal rejects cycles, naming
constants, nominal shapes and `Type.field` defaults, without retries or speculative
evaluation.

### Default resource accounting

All earlier limits remain unchanged. There are additionally at most **4096 declared
field-default nodes per compilation**, counted before graph insertion. This matches
the separate constant and nominal node caps; the combined graph has at most 12288
nodes, subject to the existing aggregate table, edge and work budgets. Defaults use
the same 32768 mixed edges and 16384 written constant-reference edges, not fresh
per-default budgets.

The shared 262144 required-work counter also charges one unit per field inspected
while collecting defaults; per declared field scanned for omissions at each required
constructor during dependency discovery and static completion; and per selected
cached omitted value inserted during required execution. Graph edge/root/completion
work and complete static/selective expression visits retain their existing charges.
Default initializers use the same 4096-node/visit and cumulative 262144 parsing limits.
No source expression is expanded at a cached use.

Stored aggregate nodes and child slots, expanded aggregate construction, and expanded
declared results each retain their separate 262144-unit budgets. Every default result
shares the **declared constant values** counter with named constants, including
primitive/Unit defaults and cached aliases. Containing required construction charges
its whole expanded result, including shared omitted children. A cached lookup itself
does not allocate another arena node or reevaluate its source.

Every omitted ordinary default charges its full expanded subobject count to the
shared 65536 materialization/repetition budget before its checked plan entry is
appended. Explicit overrides have no omitted-default charge or unused materialization;
their actual explicit expressions retain ordinary accounting. The 262144 generated-IR
budget continues to cover raw emissions and cleanup reservations, including default
materialization and nonexecuted repetition arms. Existing instruction transfers,
replacements, removals and terminator treatment are unchanged. Checked counters
reject resource exhaustion through source diagnostics, not panic or partial codegen.
Intersecting limits can reject before an individual maximum; these budgets are not
a universal time, memory or host-stack bound.

Runtime calls, borrowing/movement within defaults, field-dependent defaults, function
parameter defaults, default operators, aggregate update syntax, Optionals and general
temporary projections remain outside this implementation. This supported boundary
does not narrow the broader accepted contracts.

## Immutable static storage (v0.17)

Provisional module declarations use `static NAME: Type = required_expression;`.
Every declaration has an explicit type and initializer, immutable persistent storage,
and a distinct compilation-local identity. Statics, constants and functions share the
module value namespace; nominal types remain separate. Locals and parameters may
shadow a static. Signature origins resolve parameter-first, then to a module static.

Static initialization uses the existing required evaluator, with declared-type context,
checked intermediate arithmetic and ordinary lossless widening. Eligible non-Copy
structs are allowed: eligibility is independent of Copy and recursively excludes custom
destruction and references, including through zero-length arrays. Unit, supported
primitives, nested structs/arrays, constants, projections, repetition and explicit field
defaults are supported. Every initializer is validated and evaluated once, even when
unused. Skipped operands retain eligibility, typing and conservative dependencies;
only selected arithmetic executes. No runtime constructor or initialization guard exists.

Static tasks share the bounded mixed prerequisite graph with constants, nominal shapes
and defaults. Shapes never depend on unrelated static initialization. Omitted fields
contribute precise default prerequisites. Static declarations cannot be value prerequisites:
direct static reads reject in other static initializers, constants, defaults, lengths,
indices, repetition counts and assertions, including skipped operands.

`&NAME` and supported field/index paths create shared references to the declaration's
persistent storage. They do not materialize an owner or consume the declaration.
Different declarations retain different semantic identities even when their values or
physical addresses coincide. Direct reads (including `.len`), assignment, move, drop,
and exclusive borrowing of statics or their projections are unsupported. Grouping does
not change this. Existing reads through valid shared descriptors remain available:
primitive/Unit reads and Copy aggregate extraction create ordinary values; non-Copy
extraction rejects. Descriptor `.len` retains its existing initialization rules.

`fn port() -> &u32 from CONFIG.port { return &CONFIG.port; }` declares an exact static
origin, not an arbitrary persistent lifetime. Every reachable return must preserve that
static and canonical path. Borrowed-input forwarding retains the actual caller origin.
Static results are shared-only. Local descriptors still obey initialization, movement,
reassignment and retained-parent rules; static lifetime does not extend a local owner's
lifetime or erase a possible local origin at a join. See [memory](memory.md#immutable-static-origins).

Direct static reads, mutable/local/lazy statics, reference-valued initializers, symbolic
reference graphs, automatic promotion and public symbol ABI remain deferred. These are
implementation boundaries, not amendments to the broader CONST-001 contract. The
absent-Optional default exception and structural Copy rules are unchanged.

### Static resource accounting

All v0.16 limits and units remain. A separate **4096 static declaration-node cap** matches
the existing constant, nominal and default caps. The combined prerequisite graph can have
at most 16384 nodes, subject to the unchanged 32768 mixed-edge, 16384 written-constant-edge
and 262144 shared-work limits. Static collection/discovery, root/completion and edge
processing use the existing charges. Required parsing, evaluation, arena storage and
expanded construction remain shared; every static result independently charges the
262144 expanded declared-result budget, including cached aliases.

Module IR stores complete typed preorder values, bounded to 4096 subobjects per static
and 262144 cumulatively. It has no arena handles or initializer graph edges. Independent
validation reconstructs shape from exact types, checks every primitive and child, and
rejects missing/excess nodes, invalid identities and ineligible types before native use.
Depth remains 64. Source values may share evaluator data, but each declaration receives
its own IR value and physical storage charges.

The **1048576-byte cumulative static-data cap** bounds the sum of physical object extents
on the supported native layout: payload, internal/trailing padding, and minimum aligned
addressable backing for zero-sized values. This practical 1 MiB cap is independently
reachable below the declared-value cap (128 distinct arrays of 1024 u64 values), and
bounds encoder buffers independently of the per-object layout limit. Checked addition
rejects before allocating each encoded buffer. The same cap is checked during source
checking and independent IR validation. Inter-object alignment gaps, relocation tables,
symbol/string tables and object-format overhead are excluded; object count and existing
compiler budgets provide separate bounds. This cap does not bound the entire object
file, compilation time or total compiler memory.

Repeated borrowing emits no additional static object and incurs no fresh-materialization
charge. Each `StaticRef` instruction uses the existing shared generated-IR budget,
including nonexecuted validation arms. Cleanup reservation, instruction transfers,
substitutions, removals and excluded terminators retain their previous accounting.
Malformed IR is subject to the static shape, eligibility, expansion and physical-byte
checks independently of source-side counters. Resource rejection is a controlled
compilation diagnostic, never permission to omit data or cleanup.

## Ordinary index classification

For ordinary indexing, resolved runtime bindings and supported runtime operations distinguish
runtime-dependent indices from eligible required expressions. Classification inspects all
operands, including skipped ones; static direct reads and unresolved names remain invalid.
Eligible indices still undergo required typing/evaluation and canonical numeric conversion.
Arithmetic failure, invalid projections or resource exhaustion never trigger runtime fallback.
A genuinely runtime expression such as `index + 1 / 0` instead has ordinary runtime arithmetic
behavior. Constant subindices nested in that expression remain required. This classification
does not extend the eligibility of array lengths, repetition counts or any declaration initializer.

## Required integer conversions (v0.19)

The three [integer conversion policies](compatibility.md#implemented-integer-conversions-v019)
work in constants, defaults, statics, lengths, required indices, repetition counts
and assertions. Destination syntax supplies no operand context; exact intermediate
types precede conversion. Required checked failure is a diagnostic and cannot fall
back to runtime indexing. Dependency discovery, eligibility and typing include every
operand, including skipped expressions. Only selected operands execute: skipping may
avoid a range failure, but cannot hide an unknown name, cycle, invalid type or
unsupported operation. Every conversion node/visit uses existing parsing, expression
and cumulative evaluation budgets. Final length/index suitability and canonical
numeric region identity are unchanged.

## Required shifts and extended literals (v0.20)

Required expressions share the ordinary literal spelling, magnitude, contextual
left typing and independent count rules. Shifts retain the exact left width before
any result widening. A selected negative or oversized count is a source diagnostic;
left-shift bit loss is valid. Both operands remain subject to complete static typing
and conservative prerequisite discovery, even when logical short-circuiting skips
execution. A skipped well-typed invalid count does not execute; an unresolved name,
ineligible call or invalid literal remains invalid.

This applies to constants, defaults, statics, lengths, required indices, repetition
counts, assertions and exact indexed return contracts. Numeric results retain
canonical type/region identity independently of spelling or expression identity.
A failed required index never falls back to runtime evaluation; a binding-dependent
index keeps ordinary checked runtime behavior. Shift nodes use existing parsing,
static-visit, executed-visit and cumulative evaluation charges. Literal decoding is
linear in the written token with checked u64 magnitude storage; no normalized digit
buffer, arbitrary-precision allocation or separate digit-count cap is introduced.

## Required enum values (v0.21)

Qualified variants, exact enum equality/inequality and eligible enum-containing
constructions/projections are supported in required evaluation. Stored enum values
retain exact nominal and variant identities. Fieldless enums are materializable
independently of Copy; repeated constant/default materialization creates fresh owners.
Defaults remain explicit and are checked even when unused. Repetition requires Copy
at every count, including zero. Enums themselves cannot be lengths, indices or counts.

Enum declarations join existing bounded nominal prerequisites; skipped expressions
still resolve variants, validate types and contribute conservative dependencies.
Cached enum values use existing stored-value, construction and declared-result
charges. A selected comparison evaluates its operands in order and returns bool;
short-circuiting does not conceal an unknown variant or incompatible type.

Eligible enum statics retain persistent storage identity and exact shared-origin
contracts. Direct static reads and exclusive borrowing remain unsupported. Neither
constant materialization nor static storage grants Copy or invents a default variant.

## Required payload enums and matching (v0.22)

Eligible positional and named enum constructions retain exact nominal/variant
identity and complete typed active children in the immutable value arena. Defaults,
constants, projections of containing aggregates and immutable static initializers
share this representation. Eligibility is type-wide, including inactive alternatives;
materialization is independent of Copy and creates fresh runtime owners. No implicit
enum default is introduced; the accepted absent-Optional exception is unchanged.

Required match expressions validate all patterns, Copy bindings, arm result types
and conservative dependencies, including unselected arms. Only the selected arm
executes. Binding resolution is lexical, with nested shadowing; bindings may feed
required arithmetic, indexing and contextual repetition. Bound index/count values
are checked when evaluated, before selecting an element or constructing the result.
Unbound required subcontexts retain their existing preparation rules. Invalid unused
declarations, unsupported calls/borrows/movement, type errors and dependency cycles
remain errors. Match results can feed lengths, indices, assertions, counts and exact
return paths using evaluated numeric identity. Fieldless-only equality remains
available; payload-bearing enum types do not gain equality. No consuming required
match, arbitrary statement evaluator or runtime fallback is introduced.

## Required advanced matches (v0.23)

Required matches share typed structural/literal/range/alternative patterns and
symbolic coverage with runtime matches. Every pattern, Boolean guard and arm is
statically validated; all written guards and arms contribute conservative
dependencies. Lexical pattern bindings shadow module constants. Only the captured
value's first successful alternative is tested by its guard, and only the selected
arm executes. False guards continue at the next arm. Valid unexecuted arithmetic
failures remain unexecuted; invalid types, dependencies and operations reject.

Consuming/borrowed required patterns, runtime calls and runtime fallback remain
unsupported. Existing type-wide capabilities, defaults, precise omitted-field
prerequisites, static storage, canonical indices, repetition behavior and the
absent-Optional default exception are unchanged.
