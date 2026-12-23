# Evaluation, control flow and cleanup

Accepted semantics from EXEC-001/002 and MEM-007, including later error, callable and initialization refinements. Native machine-code execution is required; the backend and lowering architecture remain open. This document owns observable ordering, not a particular pass pipeline.

## Evaluation

Ordinary operands evaluate recursively in written order; precedence determines grouping. Complete a required operand, including checks/conversions, before the next sibling. Evaluate callable/receiver before arguments. Supplied aggregate field expressions evaluate in written order. Place establishment is not a read/copy of its contents: evaluate and validate a destination once, preserving already established partial projections while later projection expressions execute.

Short-circuit Boolean operations, fallback/chaining, conditionals, matching and propagation execute only required runtime paths, once where specified. Ordinary user-defined operators are eager unless a separate language construct says otherwise. Static parsing/name/type requirements remain; optimization does not make invalid source valid. Conditional movement is tracked across CFG joins.

An explicit move commits when evaluated into a pending owner. Invocation transfers owning arguments to the callee. If later argument evaluation fails, abandoned pending owners are cleaned, not restored to source bindings. The callable's own consuming evaluation follows the same rule. Return/propagation targets the immediately enclosing callable even when inlined; closure control targets do not escape to an outer callable or loop.

## Loops

`while` evaluates its Boolean condition before each iteration, executes its body only when true and permits zero iterations. Normal body completion and `continue` return to the start of condition evaluation, including all short-circuit operations and calls. Unconditional `loop` starts its body again on normal completion or `continue`; an empty body is valid non-completing execution. Neither construct produces a value or imposes an iteration limit.

`break` exits the innermost loop; `continue` targets only the innermost loop's continuation point. Return exits the enclosing function. These controls cannot cross function boundaries. Loop bodies establish lexical scopes on each dynamic entry. Initializers execute whenever reached, and initialization from an earlier scope instance cannot authorize a read in a fresh instance. Normal completion, break, continue and return leave their applicable scopes; the compiler applies the cleanup contracts below to supported owners with custom destructors.

Iteration preserves written evaluation order, short-circuit behavior, numeric conversion rules and checked arithmetic. Panic remains abort-only, including during condition evaluation or the body.

## Assignment and reservations

The implementation establishes direct and borrowed assignment destinations before the RHS. It permits compatible shared reads during evaluation, including `*r = *r + 1` and calls with explicit shared reborrows. It rejects exclusive borrowing/reborrowing or exclusive calls against a protected origin; moving or replacing the reference descriptor cannot retarget a pending write. Protection must be established on every reachable incoming path and discharged by the matching installation/write. This is a conservative subset of the reservation contract below, without two-phase calls or general cancellation machinery. Explicit first-class exclusive argument borrows activate immediately, so `f(&mut number, number)` conflicts even if the callee does not use its first argument.

Version 0.9 protects the resolved field for direct and borrowed field assignment. `point.x = update(&mut point.y)` and the corresponding access through an authorized parent are permitted; borrowing x or the whole object exclusively during that RHS conflicts. Compatible RHS reads remain possible, with full overlap checking at the final write. Protecting x never authorizes writing y. Joins retain possible protected regions and the possibility of no protection; discharge requires definite matching destination identity on every incoming path. The owner cannot move, die or be replaced during a pending field write, and a borrowed descriptor cannot be invalidated or retargeted. There is no per-field initialization or destruction state and no general two-phase call machinery.

Assignment establishes and validates its destination, including bounds, before the RHS. Protect intermediate projections and reserve the established target. Evaluate the complete replacement and adaptations; activate exclusive access; destroy the old initialized value if present; install the replacement **without an intervening recoverable failure**; end the reservation and clean temporaries. Changing an index variable does not retarget that established place. Copyable self-assignment is allowed; self-move conflicts initially. This is the authoritative EXEC-002.10 ordering, replacing earlier illustrative install-before-destroy wording.

Replacement preparation may temporarily retain old and new storage. If it fails recoverably before replacement, it does not replace the protected destination. This is not rollback of earlier independent committed effects; the historical guarantee also qualifies cases where evaluation independently modified or consumed the original. General mutating APIs have their documented basic/strong guarantees. Explicit early destruction and resource-reuse APIs offer control; in-place allocation growth is not guaranteed.

Built-in numeric compound assignment evaluates the destination once, reads its original value before the RHS, performs the checked operation and approved compatibility, and never silently narrows. Custom compound assignment and general writable projections remain deferred; the implemented primitive-field assignment above is the bounded exception.

Eligible mutable receivers, invocation-scoped mutable arguments, assignment and built-in compound assignment separate reservation from exclusive activation. Reservation protects identity/validity but grants no mutation. Independent overlapping reservations conflict, as do exclusive access, mutation, movement or invalidation. Compatible reads may coexist during reservation only if no conflicting loan remains at activation. Activate invocation-exclusive permissions together after arguments. Explicit first-class exclusive borrow activates immediately. Parent delegation and disjointness follow [memory](memory.md#places-loans-and-dependency-flow); no runtime lock or copy-in/copy-out is implied.

On recoverable exit, establish the outgoing value, abandon incomplete operations, cancel their reservations, then clean pending owners and exited regions while preserving independent loans and outgoing dependencies. Earlier effects and consumed sources are not undone. Callable storage is protected according to its declared access contract.

## Cleanup regions

| Construct | Lifetime boundary for remaining owners |
|---|---|
| Expression statement, initializer, assignment | Completion of expression, initialization or replacement |
| Ordinary arguments and nested calls | Enclosing full expression unless transferred |
| Boolean operands, ordinary conditional/loop tests | Operand/test completion before dependent execution |
| Pattern condition | Scrutinee survives successful branch; failed-match temporary ends before alternative |
| Match | Scrutinee survives selected arm; guard temporaries end at guard completion; false guard ends tentative bindings |
| Match arm or explicit block | Exit, after establishing outgoing value |
| Optional fallback/chaining | Relevant operand/receiver temporaries survive through enclosing expression, respecting nested explicit boundaries |
| Return | Establish outgoing value before expression and enclosing cleanup |

Borrowed temporaries must survive every use and applicable cleanup. Initially require an explicit owner binding for longer retention; no automatic lifetime extension or static promotion. Cleanup of exited regions proceeds innermost first. Loan expiry and last use are not destruction boundaries. Outgoing borrowed values must remain valid through local cleanup, including guard release.

## Cleanup and destruction

Initialized local bindings are destroyed in reverse declaration order; reassignment and delayed initialization do not change their position. Owned function parameters are cleaned after body-local bindings, in reverse parameter declaration order. Thus `f(a: Resource, b: Resource)` with a body-local `c` cleans `c`, then `b`, then `a`, excluding owners already transferred or destroyed. Remaining independent temporaries are destroyed in reverse successful establishment order. Completed structs destroy fields in reverse declaration order; tuples/fixed arrays in reverse element order. Dynamic collections document their order. Physical field placement cannot change these semantic orders.

Normal completion, return, break, continue and recoverable error/absence propagation clean live owners in exited regions, unless execution transitions to abort/external termination. Moved/uninitialized values are not destroyed by former owners. Cleanup follows transferred ownership without duplication. Recoverable partial-construction failure cleans only successful components in reverse successful initialization order; the incomplete parent's custom destructor is not invoked. [Sum-type matching](types.md#sum-types-and-matching) retains active-payload and extraction restrictions.

Explicit early destruction consumes ownership, invalidates the binding, requires no ordinary mutation permission and respects loans. A custom destructor receives exclusive lifecycle-specific access independent of binding mutability, runs before automatic destruction of remaining fields and backing-storage release, and can read/modify fields, call functions or allocate temporary resources under ordinary safety rules. Containers need no custom destructor simply to clean fields.

Destructors cannot be called as ordinary methods, resurrect or transfer the entire dying object, return an ordinary value or let references to it escape. Individual field moves are initially restricted; no duplicate cleanup. Ordinary recoverable errors cannot propagate out of automatic destructors. Handling/reporting failure and application-level completion follow [errors](errors.md#failure-guarantees-and-completion). Custom destruction is incompatible with Copy as defined in [memory](memory.md#ownership-copy-and-movement).

### Implemented recursive destruction (v0.10)

A supported nested owner needs cleanup when it declares a custom destructor or any contained nominal field recursively needs cleanup. Run the outer custom destructor first, then visit fields in reverse declaration order, recursively completing each child before its preceding sibling. Constructor evaluation order and physical layout do not change this sequence. The current receiver permits nested primitive reads, but no mutation, borrowing, owned extraction or field destruction. Containers need no custom destructor merely to clean children.

Whole-owner initialization, move, explicit destruction, replacement and conditional cleanup carry the entire recursive obligation. Existing whole-owner occupancy flags suffice; there are no per-field flags. Replacement completes its RHS before destroying the old object and installs only after all old cleanup succeeds. A panic in any custom destructor aborts remaining child/outer/caller cleanup and prevents replacement installation or outgoing-result delivery. A panic in a later initializer likewise aborts without unwinding already completed children; recoverable partial construction is not implemented. Unit-only children remain distinct semantic obligations.

Nested primitive assignment protects the complete resolved path throughout RHS evaluation. Joins retain distinct protected paths and absence; a final write requires exactly matching protection on every path. Ancestor/descendant overlap conflicts, disjoint sibling access remains possible, and whole-owner or descriptor invalidation cannot retarget a pending write.

### Borrowed results during cleanup

For the implemented explicit borrowed-return subset, evaluate the return expression and establish its outgoing reference before normal-exit cleanup. Keep that operand live until return: cleanup cannot invalidate its origin or bypass ancestor restrictions. Validated outgoing transfer may end callee-local descriptors while preserving the caller-owned capability; it does not transfer referent destruction obligations or suppress unrelated cleanup. Reverse declaration ordering and conditional cleanup flags are unchanged. A cleanup panic aborts before the caller receives any result. Borrowed-return calls during assignment RHS evaluation obey the existing protected-destination rules, including pending argument dependencies; this adds no two-phase borrowing.

## Conditional initialization and cleanup

Ordinary initialized-value operations require sufficient **static initialization evidence** on reachable paths. Conditional initialization must preserve the distinction between initialized and vacant paths. Destroy a value only on paths where it was initialized and still owns a cleanup obligation.

The compiler may use control-flow-specific cleanup paths, static analysis, compiler-generated drop flags or equivalent runtime state when static elimination is unavailable. No universal physical flag, bitmap or generation counter is mandated. Such conditional cleanup state is permitted; it is **not runtime borrow checking**. This clarifies TYPE-011.77/.94 and the MEM/EXEC cleanup contracts without imposing a production representation.

The implemented whole-place subset preserves initialization history after explicit destruction, and reinitialization establishes a new obligation. Cleanup state is reset on each dynamic scope entry; no prior iteration authorizes destruction of a fresh vacant binding. The restricted destructor receiver has no independent obligation. Return expressions are completed and their outgoing ownership preserved before cleaning remaining locals and parameters. No cleanup is inserted merely to end a structurally non-completing loop.

Track use liveness, ownership, destruction and loan liveness separately. Custom destruction conservatively retains relevant dependencies; cleanup edges participate in static safety analysis. Conservative rejection is allowed; an exact solver is not prescribed.

## Optimization and observation

Preserve results, external effects, observable mutation, allocation contracts, resource lifecycle, required intermediate checks/failure ordering, numeric behavior and defined synchronization/foreign contracts. Storage, moves, checks or allocations may be eliminated only when this behavior is preserved; there is no blanket allocator-elision license. Debug/release may differ in diagnostics and performance, not legality or safety semantics. Abort-only panic has no cleanup guarantee.

Dispatch registry mutation respects active access; deferred mutation requests are an initial library strategy, not an aliasing exception. Libraries must specify dispatch order, mutation timing, partial progress, early stopping, retry and acknowledgment where applicable.

### Implemented array construction and cleanup (v0.11)

Explicit array initializers evaluate left to right in ascending source index order. Completed values retain ownership in internal places while later initializers call or branch, then transfer once into the complete array. A later panic aborts without unwinding completed initializers. Zero-length construction evaluates no element expressions and establishes a complete owner.

An array needs cleanup exactly when it is nonempty and its element type recursively needs cleanup. Destroy elements from the greatest index to zero, completing each recursive element sequence before its predecessor. Struct custom destructors still precede reverse-field cleanup, so mixed array/struct compositions preserve depth-first semantic order. A zero-length array of resources executes no element destructors; nonempty zero-payload resource arrays execute every applicable event. Restricted receivers may inspect indexed primitive leaves, but cannot borrow, mutate, extract or destroy receiver-owned subobjects.

Whole-owner flags handle mixed occupancy and reset at scope reentry. Whole-array replacement completes its RHS, destroys the occupied old array, then installs the result and discharges protection. A destructor panic stops remaining elements, outer cleanup, installation and return/caller delivery. No element flags or recoverable partial-construction machinery are added.


### Copy evaluation in the implemented aggregate subset

Version 0.12 Copy reads observe initialized semantic components when the expression executes. Pending arguments and aggregate initializers retain that snapshot through later source mutation, calls and short-circuit control flow. An owned copied return is established before cleanup and never reloaded afterward. Whole-copy assignment evaluates its complete RHS before installation, including self-copy. Copying a field of a destructible owner neither consumes nor duplicates the owner's obligation. Explicit moves and drops still update whole-owner occupancy even for zero-component Copy values. Existing deterministic destruction order and abort-only panic behavior are unchanged.

## Implemented checked array execution

Runtime array indices evaluate once in projection order. Every applicable full-width bounds
check completes before later index expressions or a write RHS. Negative and out-of-range
indices panic even for zero-payload elements; zero-length arrays have no successful index.
A checked assignment retains its original destination across RHS calls, control flow and
index-variable changes. A failed check performs no payload access and does not evaluate the
remaining destination or RHS. Indexing introduces no cleanup or unwind behavior of its own.

## Implemented shift evaluation (v0.20)

A shift evaluates the left operand once, then the count once, then validates the
count and performs the operation. The left result is preserved across count-side
calls and control flow. A left failure prevents count execution; a count-expression
failure precedes shift validation. Neither a zero left value nor an optimizer-known
result permits suppressing required operand effects. Existing logical short-circuiting,
zero-count repetition nonexecution and abort-only panic behavior remain unchanged.

## Implemented enum comparison execution

Enum equality/inequality evaluates the left operand exactly once and captures its
variant before evaluating the right operand exactly once. Later effects, including
an explicit move of the left owner in the RHS, cannot alter that captured observation.
Inspection alone does not consume or vacate a place. Fresh variant/call-result owners
retain ordinary transfer and full-expression boundaries; observing a fresh non-Copy
result completes that temporary's consumption without creating another enum owner.

Short-circuiting retains existing selective execution. Enum runtime-index inspection
checks selection before loading and before evaluating the RHS. Bounds failure is the
existing abort-only panic, with no promised remaining cleanup. Enum leaves require no
runtime destructor, but movement/drop still changes occupancy and enum-containing
aggregates retain the cleanup order of their other components.

## Implemented basic match execution (v0.22)

Evaluate the scrutinee once, capture its selected variant, establish all selected
bindings, then execute exactly one arm. Read-only bindings capture before the arm
can replace or destroy the source. Consuming decomposition transfers every payload
component without copying a non-Copy owner or leaving a former-enum cleanup.
Bindings establish declaration order regardless of named-pattern spelling order.
An owned expression result transfers to enclosing storage before arm cleanup;
return/break/continue preserve ordinary cleanup obligations. Failed scrutinee
execution prevents selection; an arm panic aborts without later cleanup or result
delivery. No implicit Clone or partial transfer occurs. The following subset adds
arm-scoped payload borrowing.

## Advanced match commitment and cleanup (v0.23)

Capture the scrutinee once before structural tests. Bounds and authorization checks
precede payload access. Tests select the first matching alternative in written
order. Guards see fresh tentative Copy bindings and explicit shared bindings;
non-Copy consuming and exclusive bindings remain unavailable. Guard temporaries
and tentative bindings end before commitment. False guards retain the captured
owner and continue with the next arm, preserving unrelated executed effects.

At commitment, complete consuming decomposition transfers every active subtree to
exactly one visible or hidden arm-local owner. Establishment follows depth-first
declaration order, independent of written named-pattern order; arrays use ascending
indices. Ignored owners are retained, not immediately destroyed. Ordinary reverse
cleanup includes hidden owners and places later arm declarations before pattern
owners. Outgoing results enter enclosing storage before arm cleanup. Guard evaluation or tentative-cleanup panic aborts before commitment. An arm
cleanup panic suppresses subsequent installation, cleanup and outgoing delivery. No general cancellation, rollback of unrelated effects or implicit Clone
is introduced.
