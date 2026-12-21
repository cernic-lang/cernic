# Open questions

These are unresolved contracts or implementation risks, not a second roadmap. Address them when a concrete feature needs an answer. Do not infer answers from laboratory limits or provisional examples. The [roadmap](../ROADMAP.md) owns priorities.

## Safety and control flow

- How should the static checker represent loans at joins and loops, partial place protection, reservation cancellation and simultaneous exclusive activation? Preserve the accepted rules; the solver and IR are not chosen.
- How should cleanup regions, conditional initialization/drop flags and destructor-retained dependencies interact in lowering? General conditional cleanup is not implemented by the lab; modeled candidate-state rollback is not a universal language transaction guarantee.
- Which general partial moves, delayed initialization and moved-binding reinitialization forms are supported? Custom-destructor field extraction remains restricted. Detailed relocation, address-sensitive types, stable-owner transfer, pinning and self-reference are unfinished. The ordinary generic movement guarantee must survive any extension.
- What is the exact interleaving of ignored owning match payloads with extracted arm locals at selected-arm exit? The preferred boundary is retained; do not invent an order during consolidation.
- How will advanced multiple-origin lifetimes, higher-ranked/lending contracts and dynamic eligibility be verified? Borrowed shared payloads remain restricted initially. Native pointer reconstruction and trusted external-storage APIs need precise contracts beyond numerical snapshots.
- General zero-sized place identity, logical collection capacity and address equality require further work. The laboratory's controlled empty roots and compact prefixes are not general solutions.

## Types, representation and constants

- Fieldless nominal enums are implemented with explicit Copy and read-only equality inspection. Payload/match grammar, exhaustiveness, numeric mappings, generics, Optional/Result, enum-subobject/reference replacement and public representation controls remain deferred; private four-byte tags do not settle those contracts.

- Never's complete layout-query/aggregate behavior and Copy treatment remain deferred. In particular, a direct Never field together with a recursive by-value sibling in an omitted sum alternative is unresolved. Do not silently choose layout-cycle suppression or a general inhabitedness solver.
- Unit versus the empty tuple at source level is not settled by the lab's separate canonical tags. Dedicated distinct-type syntax and empty-user-enum syntax remain open.
- Exact portable target-width sets for implicit platform-integer coercions, supported target ABIs, pointer-related object limits, explicit alignment/packing/representation controls, target export formats and cross-version compatibility remain open. Synthetic profiles are not platform ABI definitions.
- Immutable static storage and exact shared static-origin return contracts are implemented in v0.17. Runtime/field-dependent defaults, direct static value reads, symbolic reference initializers/cycles, mutable/lazy statics and global cleanup remain deferred or need further decisions. The absent-Optional default exception is already settled and does not generalize named constant materialization. The v0.16 supported field-default completion order is also settled: written explicit initializers first, then omitted defaults in field declaration order.
- Exact diagnostic severity for nonzero floating literals rounded to zero; broader recoverable/floating conversion and recoverable shift APIs (the v0.19 conversion and v0.20 shift/literal subsets have provisional syntax; shift counts currently support all eight fixed-width integers independently); float equality/hash/total-order interfaces; general const functions, symbolic generic arithmetic, reflection and compile-time resource budgets remain open.
- Semantic aliases/nominal origins are established; stable package/version identity, metadata formats, module visibility boundaries, incremental caching and generic solver proof strategy are not.

## Libraries, concurrency and boundaries

- Shared-count representation/overflow policy, weak upgrade APIs, synchronization, thread transfer/sharing, affinity-sensitive destruction, async and cancellation need design. Local sharing and synchronized sharing remain distinct requirements; static lifetime is not thread safety.
- Allocator interfaces, application-default selection, retained allocator APIs, clone/fallible-clone relationships, fallible error taxonomy and destructor failure reporting remain unresolved. Explicit completion/release must follow actual platform behavior.
- Detailed C ABI, safe-wrapper obligations, linking, foreign exception/longjmp boundaries and callback quiescence need concrete implementations. The unsafe-by-default foreign-call policy is still proposed. Direct C++ support is optional.
- Exact capture/receiver/move/propagation notation, owning-return spelling, pattern grammar, custom compound operators, writable projections and the rest of the [ergonomic questions](spec/syntax.md#ergonomic-questions-retained-from-practical-programs) remain provisional. An owned call result is a fresh temporary; do not use a spelling choice to silently consume an existing non-Copy binding.
- Future unwinding, debug-only assertions, general must-use declarations and richer error composition remain future work. Initial panic is already abort-only.

## Historical tensions resolved or retained

The earlier blanket arithmetic-promotion prohibition was explicitly amended by restricted widening. The earlier proposed char size was resolved to four bytes. Assignment's destroy-before-install sequence is the accepted refinement; earlier install-first illustrations are superseded. These are existing resolutions, not new semantic choices.

TYPE-011.59 allowed different provenance enforcement mechanisms without a mandatory physical field. The approved [static-safety clarification](spec/memory.md#static-safety-and-runtime-state) now explicitly excludes inherent dependence on dynamic loan/storage/generation checking for safe native Cernic while permitting tooling and target mechanisms. The approved [conditional-cleanup clarification](spec/execution.md#conditional-initialization-and-cleanup) permits runtime drop state where necessary; “no mandatory flag” never meant “no possible flag.” No additional accepted-contract conflict was found in this focused consolidation review. This is not a soundness proof or a claim that every future composition is resolved.

## Laboratory limitations to remember

The reference-machine candidates still have trusted authority assertions, incomplete lifetime normalization, restricted initialization/prefix models and no native memory operations. Whole-state snapshots and append-only records have scaling costs. Abstract budgets omit some structural comparisons/interval checks and are not host-time/memory bounds. Cleanup can fail under exhausted laboratory event budgets without demonstrating a production cleanup-progress policy. Native padding/inactive-byte readability remains unimplemented (historical criterion 29 partial). See [experiment scope](architecture/experiments.md) before treating a model result as a language guarantee.

The implemented runtime-indexing subset uses conservative containing-array regions after the
first dynamic step. Future work includes persistent dynamic borrowing, refined disjointness,
aggregate-subobject replacement and broader temporary projections. These remain distinct from
the implemented Copy reads and primitive writes; none changes accepted long-term place semantics.

The v0.22 complete-consuming match subset deliberately avoids ignored owning
payloads: every active component transfers into an arm binding in declaration
order. Read-only matches can ignore non-Copy payloads without extracting them.
Neither subset resolves the ignored-payload cleanup interleaving question above;
persistent payload references and partial consuming patterns remain future work.
