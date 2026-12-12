# What the laboratories establish

The active [Rust crate](../../cernic-lab/README.md) is copied without source, test, Cargo or helper-tool changes from reconciled LAB-004. Checkpoint-10 accepts that baseline within its bounded experimental scope, including the F36 and F53 corrections. Historical detailed reports, failed runs and exact scope classifications remain in frozen archives preserved separately in the original development workspace, outside this repository. Closure of those experiments did not establish a complete compiler or formal soundness.

| Component | Useful evidence and possible reuse | Important boundary |
|---|---|---|
| LAB-001 identity | Primitive, nominal, alias, tuple, array and basic established generic canonicalization; structured errors | Trees rather than interning; caller-assigned declaration universe; not full inference, lifetime normalization or a generic solver |
| Primitive representation | Explicit validated targets; layout, compact validity, checked endian encoding/decoding; integer/float bit interpretation | Synthetic profiles and initialized Rust descriptions; not real ABI verification, native transfers or arithmetic |
| Layout arithmetic | Validated layouts, checked alignment/finalization/repetition/ranges, wider independent arithmetic fixtures | Numerical suitability, not allocation or live storage; logical count remains independent of byte extent |
| Aggregate/sum representation | Shared registry/resolver, compact arrays, semantic field/variant queries, explicit layout and verified compositional scalar niches | Restricted inhabitedness and niche propagation; no production placement algorithm, complete validity solver or byte-readability proof |
| Pointer/provenance | Independent pointer target facts, complete target configuration, controlled storage identity/history, bounded derivation and sequence relations | Trusted storage assertions, synthetic null conventions and snapshot evidence; no native dereference or full borrow authority |
| Ownership/initialization | Managed storage coordinator; semantic places, occupations/constructions, selected variants, restricted prefixes, obligation accounting, replacement order and rejection atomicity | Abstract resource annotations and trusted assumptions; no actual destructors, physical relocation, CFG analysis or complete ownership/loan checker |

The combined crate's recorded final baseline is **169 integration tests and one unit test**, with successful debug/release, formatting and Clippy execution in the archived corrective delivery. Those are historical execution results, not an assertion that the architectural reviewer independently reran everything or that 170 source-language programs compiled. Current commands are in the crate README.

## Mechanisms that must not become accidental requirements

Laboratory identity universes, append-only IDs, construction/occupation generations, transition assumptions and candidate snapshots are verification machinery. They can inform an independent machine but do not prescribe native runtime structures. Runtime representation metadata is a separate question under [static safety](../spec/memory.md#static-safety-and-runtime-state).

The lab's primitive alignment validator restricts alignment to storage size; this is not a universal type-alignment rule. Target size limits, derivation bounds, registry/variant limits and budget units are experimental. Root depth zero may allow one more active frame than the edge-depth count. Aggregate lookup is linear and structural comparisons are not fully charged; sum interpretation's small interval checks are not complete host-cost accounting. Scalar interval inspection is not general niche capacity. A one-byte-tag independent layout oracle does not cover every multi-byte strategy. Defensive/unreachable diagnostics were not falsely counted as executed tests.

Never omission is deliberately narrow; the recursive-sibling question remains open. Unit's ArbitraryBitPattern result concerns its unique empty representation, not arbitrary bytes or all zero-sized types. Anonymous sum payload metadata does not fabricate canonical named types. Native register/float behavior, cross-host independence, wire/foreign ABI, padding/inactive-byte readability, actual destructor execution, general zero-sized places and arbitrary sparse/nested aggregate prefixes remain unverified or unsupported. Historical criterion 29 remains partial.

## Corrections and retained limitations

F08's target-export concern was resolved within the experimental configuration model. F36 rejects sequence-bound establishment before record append, and derivation preserves logical restrictions. Numerical prerequisite evidence remains a snapshot: future transitions must check current state.

F53 demonstrated that persistent semantic place identity and an unchanged child revision could retain an expired parent-construction assumption. The corrected model binds assumptions to ancestor state/lifetime identities, including the retained serial of a partial occupation. Parent commitment or complete-to-partial change conservatively requires refresh; unaffected sibling progress in the same construction/partial occupation need not. This is a tested experimental strategy, not mandatory runtime generation metadata.

Whole-state candidate cloning provides bounded rejection atomicity but scales with retained records. Cleanup can reject when laboratory budgets cannot retain the trace, preserving responsibility without demonstrating eventual cleanup progress. Generated histories include scripted composition schedules, not arbitrary exhaustive program histories. Trusted assertions do not prove origin, aliasing, carried dependency or authority. These limitations must be addressed before reuse as an independent [execution oracle](verification.md).

Preserve the regression tests and expected outcomes when replacing these implementations. Extend or discard components based on actual compiler needs; no new mandatory laboratory series is established.
