# Development roadmap

This is the single active roadmap. Priorities follow usable implementation capabilities, not document counts, scenario percentages or a required sequence of laboratory experiments.

1. **Maintain a usable specification and workflow.** Consolidation establishes the subject documents and Git workflow; frozen history is preserved separately outside this repository. Keep them current as implementation exposes real questions.
2. **Process actual `.cernic` source â€” initial slice implemented.** The root Rust package provides `check`, `tokens` and `ast` commands with source diagnostics. It parses explicitly typed functions, direct calls, primitive bindings, assignment, expressions and explicit returns, resolves names and checks types. Integer defaulting and applicable lossless widening are implemented. The [supported grammar](docs/spec/syntax.md#implemented-frontend-subset) remains provisional; unsupported constructs are rejected.
3. **Establish typed IR and control flow â€” initial slice implemented.** `cernic ir` lowers checked syntax to typed basic blocks with primitive places, block-local values, explicit conversions and validated terminators. Nested lexical scopes, shadowing, conditional statements, short-circuit branches and structural return-path checks are supported. An independent validator checks types/references and definite initialization across reachable joins, including cyclic raw IR. The native backend now consumes this boundary; source loops now lower to cyclic IR; whole-place ownership and cleanup analysis now extend this boundary.
4. **Verify ownership and cleanup statically.** Add initialized places, moves, loans and deterministic cleanup to working programs. Exercise joins, loops, reservations and simultaneous exclusive activation, cleanup regions, destructor-retained dependencies, conditional initialization, permitted partial moves, and the distinction between ownership movement and physical relocation.
5. **Integrate independent differential verification.** Run accepted programs through a separately checked reference machine and compare observable behavior and modeled safety/lifecycle results. Remove trusted shortcuts before treating a path as independent evidence; follow the [verification boundaries](docs/architecture/verification.md).
6. **Establish native execution â€” primitive slice implemented; C interoperability deferred.** Cranelift emits native objects and the system toolchain links standalone executables through `build`; `run` executes temporary builds. Hosted CI run #3 on `main` at `31a41b5` verified Windows Server 2025 x86-64 MSVC and Ubuntu 24.04 x86-64 GNU with Rust 1.99.1 and 1.97.0, including native regressions for checked arithmetic, recursion, unit values, branch joins and short-circuit behavior, plus Linux descendant process cleanup. General C calls and a stable ABI remain future work.

**Loops and cyclic control flow — implemented in v0.4.0.** Conditional `while`, unconditional `loop`, innermost `break`/`continue`, loop-local scopes and structural non-completion lower to native cyclic control flow. Scope-entry initialization resets extend the independent fixed-point validator. Native regressions exercise iteration, short-circuit conditions and checked arithmetic.

**Initialization, structs and ownership transfers — implemented in v0.5.0.** Delayed initialization, nominal primitive-field structs, whole-place moves and static binding-state checks execute through the native backend. Declaration activation and explicit scope exits strengthen cyclic IR validation.

**Deterministic destruction and cleanup — implemented in v0.6.0.** Nominal destructors, restricted receivers, explicit early destruction, ownership transfers, normal-exit cleanup and conditional replacement execute through validated cleanup IR. Native trace tests exercise ordering, loops, returns and abort-only panic. That milestone did not include borrowing, partial destruction or a general resource ABI.

**Static borrowing and loan analysis - implemented in v0.7.0.** Shared/exclusive references, non-lexical liveness, possible origins across cyclic CFGs, borrowed parameters, primitive struct field mutation and explicit reborrowing execute natively. Independent IR validation checks capabilities, ancestry, lifetime invalidation, cleanup and protected destinations. Address-taken owners use coherent stable storage; no runtime loan bookkeeping is required. Whole-place and conservative parent-transfer restrictions remain explicit.

**Recommended next implementation objective:** a small explicit borrowed-return contract for concrete functions, starting with one declared input origin. This would exercise outgoing dependency validation beyond the current no-escape boundary. Review concrete contracts and examples first; this recommendation does not select general lifetime inference or a new compiler architecture.

These priorities overlap. A simple native path may precede the full memory model; it must clearly reject unsupported features and enforce the contracts of its supported subset. No need to finish all type research, reflection or advanced borrowing before executing a primitive program.

Use the separately preserved historical binary decoder, generic collection, streaming parser, configuration parser, resource application and callback system as practical use cases, not mandatory stage gates. A small binary inspector or log parser is a useful eventual application.

## Risks to address through implementation

Prioritize sound loans across CFG joins and loops; partial place protection; reservation cancellation and activation; outgoing values surviving cleanup; retained destructor dependencies; conditional cleanup state; partial transfer; and movement versus address stability. Implement direct field disjointness and concrete receiver-dependent results before advanced generic lending. Conservative rejection is acceptable; silently weakening safety is not.

Additional niche, packing and aggregate-placement optimization is lower priority until measured workloads justify it. Track unresolved details in [open questions](docs/open-questions.md), not a second roadmap.

## Future capabilities

Keep unfinished relocation and address-stability research, general zero-sized identity, explicit representation controls, reflection, concurrency/async, module/package contracts, advanced interfaces/lending, standard libraries, tooling and broader targets available as future work. The old mandatory sequential TYPE-011 process is retired; none of these is automatically the next task. The frontend does not continue 04.11.08 or integrate the historical reference machine.
