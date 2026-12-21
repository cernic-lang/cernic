# Failure and completion

Accepted ERR-001 and AR-09 failure refinements. Expected absence, recoverable operational failure, violated execution contracts and external/catastrophic termination are distinct, with no automatic conversion. External-input validation should ordinarily use recoverable operations.

## Results and propagation

Recoverable errors are ordinary nominal generic ADTs, conceptually `Result<T,E>` with success/error alternatives. Any eligible payload, including resources or Unit, is permitted. No mandatory Error interface, hidden allocation/metadata, stack trace, exception system or implicit success/error wrapping. Unresolved parameters need ordinary type context. Structured errors and explicit formatting/context are encouraged.

Explicit propagation evaluates once and either extracts success or returns error from the immediately enclosing callable. Optional propagation similarly returns absence only to a compatible Optional boundary. Nested Result/Optional states remain distinct; error↔absence conversion is explicit and states its information-loss/error policy. No arbitrary propagation/conversion hooks. Approved established-destination compatibility may adapt outgoing payloads; unrelated nominal errors require explicit mapping. Both paths preserve ownership, access and carried dependencies. Non-Copy owners require explicit transfer where ordinary rules require it. Initial constant expressions and automatic destructors do not support recoverable propagation; future eligible functions have their own [constant execution](constants.md) scope.

Diagnose unintentionally discarded Result values, preferably a warning promotable to error. Deliberate discard still cleans the value. General must-use declarations are intended. [Execution](execution.md) defines outgoing ownership, pending moves and cleanup; propagation is ordinary control flow, not unwinding.

## Panic and checks

Initial panic aborts the entire process, including from worker threads or callbacks into a foreign host. It never returns normally, cannot be caught as Result/Optional, and guarantees no stack cleanup. Recovery/unwinding is future research, not a compatibility promise. Explicit abort, forced termination and power failure likewise lack cleanup guarantees.

Ordinary checked integer failures, invalid shifts, bounds violations, absent checked extraction and failed ordinary assertions panic at runtime. IEEE float behavior is unchanged. Invalid literals and failed required constant evaluation are compile-time errors; optimizer discovery of an ordinary runtime failure does not change its semantic category. Mandatory checks/failure behavior agree in debug and release; proven redundant checks may be eliminated. Debug-only assertions are deferred.

In the v0.19 subset, `T.checked(value)` is an exact integer conversion with
abort-only failure, not a recoverable Result/Optional operation. Required failures
are source diagnostics. Wrapping and saturating conversions do not fail for valid
integer operands, but retain failures and effects from evaluating those operands.
See the [implemented conversion policies](compatibility.md#implemented-integer-conversions-v019).

Panic diagnostics should provide category, message and location where available. Minimal reporting must not inherently depend on successful general heap allocation; reporting is best effort, termination is not. Operand details and stack traces are intended. Arbitrary hooks are deferred and cannot resume execution. Destructor panic interrupts a pending return and removes remaining cleanup guarantees; avoid it for routine operational cleanup failure. No general static no-panic proof is required.

## Failure guarantees and completion

Safe recoverable failure preserves validity and cleanup obligations of surviving values: the basic guarantee. Strong unchanged-on-failure guarantees are operation-specific and must hold on all applicable recoverable paths; prefer them for simple reservation. Document validity, ownership, partial progress and external commitment independently. Error does not mean unchanged state, retained ownership, zero progress or no effects. No mandatory error metadata represents these dimensions.

Once a consuming call receives an owner, its source remains consumed on either outcome. The callee can return it explicitly, transfer it elsewhere or destroy it according to contract. There is no implicit conditional move or automatic reconstruction of released ownership.

Ordinary allocation failure panics; explicit fallible APIs return typed errors. Capacity overflow, exhaustion, limits and unsupported alignment should be distinguished where meaningful, with exact taxonomy open. Fallibility cannot prevent OS termination. Ordinary Clone produces a usable duplicate or may panic; separate typed fallible duplication is intended. Recoverable partial clone failure cleans successful components and leaves the original valid, without rolling back arbitrary external effects. Copy and Clone/fallible-Clone do not universally imply one another.

Completion, release and destruction are distinct. Explicit flush/finish/close/commit operations report application completion where success matters; a transaction destructor may attempt rollback rather than commit. Automatic destruction cannot propagate ordinary recoverable failure, though it may handle fallible operations internally. Guaranteed cleanup means required operations execute under applicable conditions, not that external operations succeed.

Release accounts for ownership on every recoverable path. Return a retained owner only if it remains valid; ended ownership cannot be reconstructed or released again. An uncertain external state exposes only justified capabilities and accounts for remaining obligations. External effects can precede reported success: distinguish known noncommitment, known commitment followed by failure, and uncertainty where relevant. Retry, compensation, rollback, acknowledgment and verification are explicit operation-specific policies. Visibility, durability and completion differ. Result, cleanup and assignment are not transactions.

## Foreign boundaries

C interoperability is an accepted requirement; detailed FFI design is provisional. Translate foreign statuses, null pointers and error state according to the actual contract, and explicitly translate exported Result values to compatible representations. No undocumented nonlocal control transfer across Cernic frames. Foreign exceptions, longjmp, cancellation and exact ABI mechanisms remain unresolved. Initial panic also terminates a foreign host.

Safe wrappers must account for retention, aliases, allocator/deallocator compatibility, release outcomes and callbacks. The proposed direction is unsafe foreign calls by default, explicit C-compatible layouts and calling conventions, explicit strings and pointer adoption, followed by safe wrappers. That proposal is not a completed FFI specification. C interoperability does not require compiling to C, C syntax or C memory management. Direct C++ support and binding generation remain future possibilities.

## Implemented shift failures (v0.20)

Negative counts and counts at least the left operand width fail before the machine
shift, including full-width u64 counts. Required evaluation reports the applicable
count error; native execution reports `shift count out of range` and aborts. Operand
failures retain written evaluation order. Outgoing bits from a left shift are
intentionally discarded, not arithmetic overflow. Malformed literal spellings and
unrepresentable magnitudes are source errors, including in skipped operands.

## Implemented enum diagnostics

Unknown/duplicate variants, incompatible nominal identity, unavailable or unauthorized
inspection, unsupported enum operations and exhausted variant budgets are source
errors. Invalid unused constants/defaults/statics remain errors. Raw IR validates
variant identity and type before native emission; an arbitrary integer encoding is
not a valid enum. Enum indexing retains existing bounds-panic behavior and diagnostic
category; fieldless enum comparison introduces no new runtime failure category.
