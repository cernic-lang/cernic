# Compiler direction

This is implementation direction, not an additional language specification. The compiler is one Rust package with a source frontend, validated typed control-flow IR and a Cranelift native backend. Cernic's own code forbids unsafe Rust; backend dependencies have their own implementations. A finite CFG loan analysis checks the supported borrowing subset. The historical laboratory remains separate.

The compiler processes actual `.cernic` files as described in the [roadmap](../../ROADMAP.md), retaining source spans and explicit diagnostics. The [implemented grammar](../spec/syntax.md#implemented-frontend-subset) is provisional and deliberately bounded; unsupported source constructs are rejected.

## Current typed IR

`ir.rs` defines typed three-address instructions over primitive and nominal aggregate semantic places and instruction-result values, basic blocks, and return/jump/branch terminators. Function, place, block and scope IDs are vector indices; value IDs are unique per function and usable only after definition within the same block. Each block has a separate single terminator slot, so multiple terminators and instructions after a terminator are not representable. Incoming parameter instructions explicitly provide argument values at entry, which are stored into parameter places. Unit is a distinct type/value, including call results, with no integer encoding.

`lowering.rs` consumes the checked AST and indexes the existing span-keyed identities, types and widening records; it does not resolve names or infer types again. User places retain local identities, mutability, declaration order and lexical scope IDs. Scopes retain parent relationships and source spans; instructions and terminators retain active scope and source spans. Cleanup elaboration uses this metadata to emit normal-exit destruction. Places do not prescribe physical stack allocation; address selection belongs to the backend; partial resource lifecycles remain unsupported.

Short-circuit expressions use branches and internal Boolean places written on both paths before a join load. Earlier binary operands and call arguments are saved into internal places before evaluating later operands, so surrounding values survive any nested control flow without cross-block temporary references. This deliberately simple lowering may create redundant stores/loads; no optimization, phi nodes or SSA construction is performed. Explicit widening occurs at the recorded conversion site and preserves established intermediate arithmetic. Directly signed literals become signed constants, including minima; ordinary negation remains an instruction. Arithmetic instructions inherit the accepted checked Cernic semantics, not host or backend defaults.

`binding_analysis.rs` supplies one shared CFG analysis for source checking and independent raw-IR validation. `check` performs type/name checking, raw CFG lowering, binding-state analysis and loan analysis; lowering for IR/native use runs `cleanup.rs` and independently validates the resulting structural, type and cleanup invariants. Source errors retain operation spans, while malformed raw IR produces validation errors.

Explicit `Declare`, `EnterScope` and `ExitScope` operations establish activation and dynamic instances. Every reachable edge must agree on its exact active lexical scope; entry must follow the scope parent, exits must match the active scope, place access must be lexically valid and returns must exit nested scopes. Break, continue and normal completion emit the required exits. Missing markers cannot silently preserve initialized locals across reentry.

A finite union fixed point retains possible inactive, vacant, initialized and ended (moved or destroyed) states for each place. This preserves definite/possible value existence and immutable initialization history, distinguishing initialization from replacement even where both use `Store` physically. Entry activates only parameters and root internal places; source locals require declarations. Operations are checked after convergence, never against intermediate iterations. Reentry clears local history. Whole-destination `Protect` markers prohibit movement during RHS evaluation, including across short-circuit branches, until the final store. Protection has separate possible-protected and possible-unprotected alternatives at CFG joins. A replacement/reinitialization must be protected on every reachable incoming path; a mixed-protection store is rejected even for first initialization. Movement, destruction and duplicate protection are rejected when protection is possible. A completed installation discharges the destination protection obligation. No outstanding obligation may cross a normal lexical scope exit or function return in this whole-place subset. Cyclic analysis retains the unprotected function-entry boundary and validates only after convergence; it does not prove termination or require a non-returning execution to complete a pending assignment.

Only user-local descriptor/owner assignment destinations use `Protect`. `ProtectRef` separately protects a borrowed write target, including through immutable reference parameters; it cannot authorize replacement of the descriptor. Parameters are immutable incoming owners: their initial stores do not require protection, and initialization history forbids subsequent stores even after movement. Compiler-generated internal places retain explicit Copy/move and initialization checks but do not participate in user-destination protection; their stores transport intermediate values. This is restricted whole-place protection, not general reservation machinery.

`Store` remains in pre-cleanup IR and for trivially destructible values. Generic stores are forbidden for recursively destructible values at the validated boundary. Using converged incoming states, `cleanup.rs` replaces them with `Initialize` for absent values, `Replace` for definitely occupied destinations, or conditional `Replace` for mixed occupancy. `Replace` is a single exclusive effect whose input value has already been evaluated: destroy the displaced owner, install the new value, then discharge protection. Its indivisible semantics prevent an instruction from installing before destruction or interleaving a recoverable failure. Panic inside the destructor aborts before installation. This represents the initialization-versus-replacement information missing from the v0.5 generic store contract.

`Destroy` ends an explicitly selected whole value lifetime. `Cleanup` and `CleanupIf` execute automatic destruction immediately before the matching scope exit or root return, in reverse lexical declaration order; parameters follow locals in reverse parameter index order. The validator checks actual incoming occupancy, required protection, receiver restrictions, outstanding obligations, the exit being cleaned and cleanup order. Missing/double/incorrectly conditional cleanup is rejected. `EndExpression` marks ordinary full-expression boundaries, which cannot retain pending owned results or destructible internal places. Unconsumed block-local owned values are rejected; only the outgoing return value may remain across return cleanup. Internal argument spills transfer their values and cannot duplicate ownership. In this grammar, remaining independent expression temporaries are discarded call results; these are explicitly destroyed at their full-expression boundary. More general expression forms and temporary lifetime extensions require further representation work.

Conditional effects refer directly to the selected place's cleanup flag (`flag(@p)`), not to an independently supplied Boolean or arbitrary flag identity. The IR defines establishment on installation, discharge on movement/destruction and reset on fresh scope entry. There is no generic flag-write instruction. The backend allocates an I8 SSA flag only for places named by conditional effects, executes these specified transitions, and expands each conditional effect into a test/call/join. Thus unrelated flags and stale flag writes are unrepresentable, while validation still independently checks whether a conditional effect is appropriate. These flags execute cleanup; they never authorize a read, move or borrow at runtime. Definite owners require no cleanup flag.

Nominal types and field identities remain in IR. `Construct` creates complete aggregate values; `Field` reads only primitive fields; `Move` invalidates source places. `Load` is restricted to Copy types. Non-Copy instruction results must be consumed exactly once within their defining block; internal aggregate places cross CFG boundaries using moves. Static instruction IDs can produce fresh dynamic values on each iteration. Structural/type validation also applies to unreachable blocks; binding-state diagnostics ignore unreachable paths.

Loops retain ordinary jumps and branches and a stack of innermost continuation/exit targets. While continuation starts before condition evaluation. Unconditional exits are allocated only for reachable breaks. No operation requires runtime ownership registries or clearing moved payload storage. Conditional effects use only the cleanup state described above. The combined validators establish whole-place cleanup and supported borrowing guarantees, not partial moves/destruction or general memory soundness.

## Current native backend

`backend/cranelift.rs` consumes only `ValidatedProgram`, declares all internal function signatures before defining bodies, and lowers instructions/blocks without repeating name resolution or type inference. The five direct Cranelift crates are pinned to compatible 0.137.1 versions; Cargo.lock records transitive versions. I8/I16/I32/I64 carry integer bits while semantic types select signed operations; Boolean payloads are canonical I8 0/1. Unit parameters, values, places and returns have no machine payload, but their source evaluation and calls remain. Nested structs recursively decompose into primitive-leaf SSA variables and flattened internal arguments, omitting unit payloads. Aggregate returns use a hidden pointer to caller-owned scratch storage with one eight-byte slot per recursively expanded primitive/unit component; unit slots are never read or written. This narrowly scoped indirect-return strategy avoids assuming arbitrary native multi-value returns on Windows or Linux. It is an internal implementation choice, not a source layout or public ABI.

Destructor associations retain nominal type and function IDs. `Receiver` places are initialized directly from incoming decomposed fields, with no intermediate owned parameter or automatic receiver cleanup. Destructors use the same internal scalar argument convention as ordinary struct inputs, including calls with no payload for all-unit-field structs. Cleanup calls preserve live SSA values and aggregate return results; the caller-owned return scratch slot is storage, not a second semantic owner. This is an internal implementation choice, not a stable destructor ABI.

Native unit tests instrument only an ordinary `record(i32)` helper body with a `cfg(test)`-only `Trace` IR effect. Actual compiled destructor bodies call that helper. Each executed helper emits eight hexadecimal ASCII bytes through the existing native write mechanism; an event records that the body reached that call, not that the destructor later completed. Exact sequences detect omissions, duplicates, order errors and cleanup after panic. ASCII avoids Windows text-mode newline translation. Production binaries contain neither the Trace instruction nor recording lowering, and no production syntax or CLI option enables it. Native tests share `tests/support/process.rs` with existing tests for bounded execution and descendant termination on both hosts.

Local symbols use function IDs and stay separate from runtime imports and the generated exported native `main` wrapper.

Cranelift variables represent non-address-taken primitive places and reference descriptors; Cranelift performs internal SSA construction and register allocation. All blocks are created before lowering and sealed after edges are complete, including loop back edges and generated failure blocks. Scope-entry markers reset any associated cleanup flags; subsequent installations define new iteration values. Cranelift verification runs before function definitions and object emission. Verification failures are compiler defects. Host-native ISA detection and calling conventions are used; these choices establish neither cross-compilation nor a public Cernic ABI.

Signed/unsigned add, subtract and multiply use overflow-result instructions followed by explicit failure branches. Negation checks MIN; division and remainder check zero; signed division also checks MIN / -1. Signed remainder substitutes +1 for a -1 divisor before the backend remainder operation, giving zero without invoking hardware/backend division-overflow behavior. Widening sign-extends signed sources and zero-extends unsigned sources to the validated destination width; constants retain their validated bit patterns, including u64::MAX. Backend optimization is disabled for this milestone; ordinary backend legalization does not change required Cernic checks or source evaluation order.

Failure blocks write static operation/location messages to stderr using `_write` (Windows) or `write` (Linux), then terminate the process using `TerminateProcess` or `abort`. No allocation is required for generated diagnostics. A defensive explicit trap follows the non-returning termination call; required arithmetic failures do not rely on accidental hardware faults. No unwind/cleanup behavior is introduced. Full debug information, stack traces and operand-value diagnostics are deferred.

`backend/linker.rs` uses the installed MSVC linker/runtime/SDK on Windows or the system C compiler driver on Linux, with structured arguments and an optional `CERNIC_LINKER` executable override. `backend/mod.rs` stages objects/executables in unique directories and publishes completed output by rename, preserving old output on failure and protecting source paths. Object-only emission omits the native entry wrapper. The [native command guide](../../CONTRIBUTING.md#native-compiler-commands) documents toolchains, verified hosts, exit-status behavior and limitations. The standalone native path is not an interpreter, JIT, C transpiler or historical reference-machine integration.

## Static references and coherent native storage

Safe references retain `Reference { mutable, to }` types in semantic IR; the nonrecursive referent type excludes references to references. `Borrow`, `Reborrow`, `ReadRef` and `WriteRef` use resolved places and bounded semantic projection paths. `ProtectField`/`WriteField` express direct primitive mutation; `ProtectRefField` protects an exact borrowed field, while `ProtectRef` protects the unprojected referent. Copy and movement use existing `Load`/`Move` operations, with exclusive references treated as non-Copy values. A reference descriptor is never the owned referent. Neither destructor receivers nor descriptor storage can be borrowed.

`loan_analysis.rs` derives provenance from these operations, incoming reference parameters and actual Copy/move/store flow. Static borrow/reborrow/parameter result IDs identify loans; loans retain kind, immediate semantic regions and possible parent loans. A forward union fixed point computes reference-place loan sets, derived region sets and possible parent sets. A backward fixed point computes live reference places and block-local values. Assignments kill previous descriptor values; internal argument spills retain pending uses across short-circuit control flow. All reachable operations are checked only after convergence, with no iteration cap. Both domains are finite; unreachable blocks cannot contribute facts.

At each instruction, live references activate their loans and all ancestors. Authorized reference access may use its ancestors; conflicting overlapping independent and descendant access is rejected; disjoint sibling fields remain available through authorized capabilities. Calls check declared capabilities and pairwise conflicting argument origins. Callees treat incoming exclusive origins as disjoint, justified by caller validation; incoming shared origins may alias but grant no write capability. There is no external safe-reference ABI.

Every origin-invalidating instruction, including elaborated cleanup and scope reset/exit, checks these live dependencies. Thus a reference needed after an invalidation is rejected there, even when a loop will reexecute the same static borrow or reuse the same stack slot. This avoids treating a static ID as a dynamic epoch. Parent descriptor movement, reassignment, destruction and ordinary scope exit with live descendants are conservatively rejected; the validated outgoing-return exception is described below. Parent sets accumulated across executions and possible-origin unions lose path correlation; cyclic derivation graphs are rejected. These limits are documented separately from the broader memory contracts.

Binding facts retain distinct possible direct-protected, borrowed-write-protected and unprotected alternatives. Each discharge requires the matching protection on every reachable predecessor. Origin checks forbid conflicting exclusive borrowing, reborrowing and calls during RHS evaluation, while permitting compatible shared reads. A protected descriptor cannot move or be replaced. Borrowed primitive writes discharge only borrowed-write protection; ordinary installation cannot discharge it. No general two-phase reservation algorithm is implemented.

`check` runs these same analyses before cleanup elaboration. Independent validation reconstructs facts from raw IR, then checks elaborated effects; it does not trust lowerer-provided loan annotations. Hand-built malformed IR tests cover reference fabrication, capability duplication, origin flow, ancestry, cyclic lifetime invalidation, cleanup and protection. Function entry still has no CFG predecessors, including unreachable ones, so incoming capabilities cannot be reacquired by cyclic entry execution.

The native backend represents references as pointers on the supported 64-bit hosts. Each owner whose address is taken receives one stack slot for the entire function; every direct read, installation, field access, move and destructor invocation uses that same storage. Non-address-taken owners retain scalar/SSA representation. Addressable aggregate layout uses checked natural primitive alignment, checked offsets and final size/alignment. Unit fields carry no bytes; a unit or all-unit owner still receives at least one byte for address generation. Semantic origin identity never depends on pointer equality. These are private implementation choices, not a public ABI.

Transfers load the current memory payload into existing aggregate call/return conventions. Conditional destruction loads fields only on the occupied path. Mutation through references therefore reaches direct reads, ownership transfers, replacement and destructors without stale SSA snapshots. Loan and protection markers add no runtime bookkeeping; existing conditional cleanup flags remain cleanup machinery.

## Semantic information and lowering

### Focused v0.7 loan authorization review

Adversarial source CLI tests in `tests/loan_soundness.rs` and independently built graphs in `tests/borrowing_ir.rs` did not reproduce incorrect acceptance. The analyzer and native storage implementation were left unchanged. This is evidence for the supported subset, not a proof of general borrowing soundness.

Possible parent sets are not intrinsically definite authorization. The current exemptions rely on the surrounding restrictions together: exclusive descriptors cannot copy, block-local exclusive results have one consumer, moves invalidate their source, and ending a parent descriptor with live descendants is rejected. Reference liveness includes copies, moves and pending call spills. Thus attempts to assemble an accessed set containing both a parent and its still-live exclusive child are rejected at the capability transfer, before the joined access can exempt the child. Hand-built fixtures reinitialize the moved child on the other branch, ensuring this test reaches the parent-transfer restriction rather than merely failing definite initialization.

Static identity equality alone also does not establish dynamic equality. Reexecuting a root exclusive borrow conflicts with any still-needed prior instance through `owner_access`, which has no identity exemption. Reexecuting an exclusive reborrow checks access through its parent, where the previous child is a conflicting descendant, not an ancestor. Attempting to make the child an ancestor of that parent produces a rejected cyclic derivation graph. A shared descendant retains its exclusive ancestors in the active set. Multiple executions of shared-only loans can coexist legitimately. The raw loop fixtures deliberately use root-scope internal storage and acyclic parent graphs: rejection does not depend on lexical scope exits or cycle detection alone. The parent graph check is one restriction, not a standalone dynamic identity argument.

For descriptor operations, `end_descriptor` checks possible static parent-place dependencies conservatively, including internal places. Copying an independent shared descriptor, or dropping its unrelated copy, need not access the referent or transfer exclusive authority. Those cases remain accepted. Moving an exclusive parent becomes valid after descendants' final uses. Relaxing these restrictions, adding escaping references or permitting more descriptor storage operations requires reviewing the exemptions again; replacing parent unions with intersections alone would lose required may-origin and ancestor-conflict information.

The source cases below invoke the actual `check` command and assert ordinary diagnostics (exit 1); valid counterparts also pass cleanup elaboration and independent validation. Contracts are the accepted [loan/dependency rules](../spec/memory.md#places-loans-and-dependency-flow), [initialization/storage validity](../spec/memory.md#initialization-and-storage), and [destination reservations](../spec/execution.md#assignment-and-reservations).

| Attempted execution (test case) | Actual unchanged-analyzer result and contract relevance |
|---|---|
| `join_parent_transfer`: choose parent or child, then use the original child | Rejected as possibly moved; exclusive capability cannot duplicate. This case alone does not test the ancestry exemption. |
| `possible_access_union`: transfer parent on one path; transfer and reinitialize child on the other | Rejected by parent-descriptor restriction. On the parent path the original child remains live despite the joined accessed set containing its identity. Independent IR reaches the same restriction. |
| `possible_parent_write`: select either owner, derive a shared child, write parent before reading child | Conflicting access; delegated shared access suspends parent writes for either origin. |
| `possible_origin_replace`, `possible_origin_destroy`: select either owner, invalidate one, then read reference | Conflicting access; the path selecting the invalidated owner must remain valid. |
| `repeated_exclusive_borrow`, `repeated_reborrow`: save iteration-zero capability, recreate at the same site, use both on iteration one | Conflicting access at recreation. Independent IR rejects both acyclic graphs; consuming the old capability's last use before recreation is accepted. |
| `reassigned_parent`: replace parent while child will still be read | Conservative parent-descriptor rejection, not a claim that descriptor replacement alone always invalidates physical storage. |
| `shared_child_owner_read`: independently read owner before its shared child finishes | Conflicting access through the retained exclusive ancestor. |
| `nested_ancestor_transfer`, `copied_descendant`: move exclusive ancestor into a call before a nested/copied descendant's final use | Conservative parent-descriptor rejection; copies do not erase ancestor dependencies. |
| `pending_call_child`, `pending_call_sibling`: evaluate one derived argument, then move parent or derive a conflicting sibling | Parent restriction or conflicting access; internal argument spills keep earlier capabilities live until the call. |
| `cyclic_derivation`: repeatedly assign a reborrow back to its parent | Conservative cyclic-capability rejection; no claim of an independently demonstrated unsafe execution. |
| `protected_reborrow`: pass an exclusive reborrow while evaluating the same destination's replacement | Protected-origin rejection, as required by the supported reservation subset. |
| `loop_origin_instance`: save a loop-local reference, read it in the next iteration | Conflicting scope exit; physical slot reuse cannot renew the old origin. |
| `changing_nested_parents`: change outer parent in iteration zero before nested child's read | Conflicting borrow of a possible origin (the union also contains the next iteration's origin); a counterpart changing parent after the final nested read is accepted. |

Additional raw join fixtures select two parent identities with either the same or different origins, then derive nested children. Parent access before the child's final use is rejected; access afterward is accepted. Valid source counterparts cover branch-dependent reborrowing, repeated exclusive borrows with nonoverlapping uses, simultaneously live shared instances, changing parents after final use, and legitimate shared-descriptor copies. Existing regressions continue to cover cleanup invalidation, definite protection, calls and the prohibition on CFG predecessors of function entry.

### Borrowed-return representation and authorization review

Version 0.8 adds `BorrowedReturnContract { origin_parameter: usize }` to resolved signatures and IR functions. All signatures are available before bodies; independent validation checks every signature before analyzing calls. Contracts require one in-range reference parameter, identical referent identity and compatible capability. AST output shows the textual origin; IR prints `from argN`. Reference-valued calls and return operands retain their semantic reference types.

Equal-capability call results inherit the selected argument's loan set. Shared access copies; exclusive access transfers after ordinary one-consumer and moved-from checks. This also models a callee's internally derived return because the transferred argument capability already provides the caller-visible restriction; callee-local descriptor IDs must not escape. Exclusive-to-shared calls instead create a shared result loan with the selected argument's loans as ancestors and no callee descriptor dependency. The consumed exclusive input remains in that lineage, preserving the existing exclusive-ancestor policy. No non-origin argument is added to result provenance. Existing liveness releases its temporary dependency after the call unless independently needed.

The backward fixed point seeds reference-valued return operands, keeping outgoing origins and ancestors active through cleanup. Every reachable return independently requires each possible returned loan's root origins to equal the singleton declared parameter. Empty, local, unrelated and mixed origins fail. For `ExitScope` only, an already computed return value satisfying that test is excluded from the **descriptor-termination** active set. Every other live key still contributes its full lineage. Owner invalidation checks retain the full active set, and ordinary move, reassignment, destruction and scope reentry receive no exemption. This uses the existing explicit terminator operand rather than trusting a lowerer-supplied escape flag. Raw tests check both valid nested outgoing descriptors and a separately live descendant that must still prevent parent termination.

A final focused raw-IR review also checks operations **after** an exempted `ExitScope`; no terminal cleanup-only suffix is required for this descriptor exemption. The return operand is an already defined, immutable block-local value with a unique ID, and stays live until its return terminator. The exemption only removes that key from that exit's descriptor check, not from subsequent instruction checks or owner invalidation. Leaving a scope clears its descriptor provenance and binding state; lexical validation rejects access or reinitialization outside that scope. Reentering the scope uses the complete active set and rejects resetting a parent retained by the outgoing capability, even if raw IR then attempts to reinitialize it. Reentering an unrelated sibling scope and ordinary work on independent storage remain valid.

Subsequent reference accesses and calls still check all active ancestors. A shared outgoing value may be copied and used after the exit, but its final return keeps the origin restricted after those copies' last uses. An exclusive outgoing value cannot also be stored or passed: independent consumption checking rejects its second consumption at return. Other live descendants contribute their own keys and lineages and still prevent parent termination; ending their final uses before exit is a valid counterpart. Shared-only descendants permit compatible ancestor reads, while an intermediate exclusive ancestor retains its restrictions even for a shared outgoing result. The focused cases in `outgoing_exit_keeps_later_operations_constrained` and `post_exit_reference_uses_preserve_outgoing_liveness_and_consumption` reproduced no defect, so the existing analyzer, scope-exit validator and native return implementation remain unchanged.

`validate_return_contract` is shared code, not a source-only assertion: the independent validator supplies raw parameter/result types and the optional resolved index for every function before checking bodies. It requires a contract exactly for reference results, uses checked parameter indexing, requires a borrowed input, compares exact referents (including nominal identity), and rejects shared-to-exclusive escalation. Separate raw-IR type validation rejects nonexistent nominal IDs even when input and result IDs match. Existing negative fixtures and `raw_signature_contracts_cover_nominal_identity_and_extreme_indices` cover these boundaries with valid primitive, unit, nominal and capability counterparts; no AST or source name-resolution information is consulted.

The renewed review preserves possible-parent unions and the existing access exemptions. Equal-capability calls introduce no new static identity that could equate separate invocations. Repeating an exclusive borrow still checks the owner without an identity exemption; repeating an exclusive reborrow still checks the parent against the old child. An attenuating call consumes an exclusive argument whose acquisition/transfer must already pass these checks, and its shared result keeps that exclusive ancestry active. Its static result ID alone cannot authorize reacquisition. Exclusive instruction results still have one consumer, descriptors cannot copy, and moved descriptors do not revive. Call arguments retain pending liveness and pairwise conflict checking. Forwarding and recursion apply validated signatures without recursively expanding bodies.

`tests/borrowing_ir.rs` extends the prior independent graphs with returned results from possible caller parents, repeated call sites (including attenuation), nonoverlapping counterparts, shared dynamic instances, and the possible `{parent, child}` access union. The latter still reaches the parent-transfer restriction with definite initialization on both branches. Other raw cases cover contract indices/types, fabricated/local/wrong/mixed origins, internal places, exclusive result duplication, invalidating cleanup with a live return operand and the narrow descriptor-exit exception. `tests/borrowed_returns.rs` checks source and actual CLI rejection of parent movement/reassignment, copied and nested descendants, pending nested calls, protected destinations and stale loop instances. Existing v0.7 cases remain in place. This review did not reproduce an authorization defect with the chosen representation; these regressions and invariants are bounded evidence, not a general soundness proof.

At the v0.8 boundary, conservative restrictions included no field disjointness. The remaining restrictions include no predicate correlation, no ordinary descriptor escape, possible-parent unions may overrestrict paths, and cyclic derivations are rejected. Returning directly from a nested scope is supported; first exporting a derived reference into an outer binding while ending its parent descriptor remains rejected. Contracts do not introduce general lifetime solving, reference-containing aggregates or automatic borrowing.

Native lowering already maps reference-typed values to pointer-sized scalar arguments/results on supported 64-bit hosts. Enabling reference results through validation therefore uses the existing direct call/return path unchanged, including unit and all-unit-struct referents; aggregate scratch-return handling remains only for owned structs. New native fixtures exercise shared/exclusive forwarding, recursion, restored parent access, full-width mutation, nominal structs and both branch outcomes. Test-only destruction traces establish callee cleanup before caller observation, updated eventual destructor payloads, single destruction obligations and abort before result delivery when cleanup panics. No runtime loan/provenance fields are added and this remains a private ABI choice.

For v0.8, local verification on Windows x86-64 MSVC passed production debug/release tests with Rust 1.99.1, production tests with Rust 1.97.0, formatting and Clippy with warnings denied. The unchanged laboratory tests also passed. The Windows smoke script directly executed all twelve examples in isolated temporary output paths: factorial returned 120, gcd 21 and every other example (including both new examples) 42. CLI output reports `cernic 0.8.0` and shows the resolved contracts. Ubuntu WSL was present but had no Rust or C compiler tools on its PATH, so Linux execution and the Linux smoke script were not run locally. The unchanged four-job hosted CI must verify Linux after operator publication; no hosted result is claimed for this branch.

### Field-sensitive representation and renewed authorization review

At the v0.9 boundary, the implementation represented `Region { root: Origin, field: Option<usize> }` separately from loan identity and ancestry. `None` denotes the whole object. Central overlap and containment operations use semantic root/field identity, never native offsets. A loan's immediate regions are reconstructed from direct borrows, incoming parameters, explicit projections and actual reference flow. A derived loan applies its optional projection to each parent's immediate regions in the finite forward fixed point; it does not union ancestor regions into its own authorized region. An unprojected primitive reborrow preserves its existing field. Independent type checking prevents a primitive capability from projecting again or becoming a nominal whole.

The complete active set still includes ancestor loans with their original regions and capabilities. Owner accesses compare their actual field or whole region against that set. Reference accesses must fit every possible immediate region, then use the existing capability/ancestor exemptions with overlap checks against other active loans. Whole-owner invalidation uses the whole region. This permits a parent to access undelegated siblings while retaining restrictions from a whole-object exclusive ancestor against direct owner access. Descriptor termination remains a whole-descriptor check.

At that boundary, `BorrowedReturnContract` added an optional resolved field index (superseded by paths in v0.10). The shared signature helper checks contract presence, checked parameter/field indexing, borrowed nominal input for projections, exact projected primitive referent and capability compatibility before bodies. Independent validation supplies raw types and struct tables, not source resolution assertions. Each outgoing loan's immediate regions must equal the singleton declared parameter/field region; sibling and mixed possible regions fail even when their ancestor root matches.

Call classification tests explicit projection and capability attenuation separately. Every projected result creates a derived loan with the actual origin argument's loans as parents, including exclusive-to-exclusive projection. Unprojected equal-capability calls keep the existing transfer/copy identity, preserving a field passed through a primitive identity helper. The derived result retains the whole input where applicable, without exporting callee descriptor IDs or creating an independent root. Return values remain ordinary native pointers.

Destination protection retains whole-place occupancy flags and adds a finite set of exact `(borrowed, optional field)` alternatives per destination. `None` in that set represents the possible absence of protection. Joins preserve every alternative; discharge requires exactly the matching marker on all paths. Loan checks use all possible protected regions, while binding checks prohibit invalidating or retargeting their owner/descriptor. Whole-object initialization and destruction do not acquire per-field flags. The existing source language cannot nest assignment statements as expressions; multiple pending reservations on one descriptor remain conservatively rejected.

The focused raw-IR review retains every v0.7/v0.8 authorization regression and adds projected variants for the possible `{parent, child}` access union, branch-dependent sibling parents, repeated projected call sites, scope instances, incoming entry cycles, exact protection joins and outgoing scope exit. These fixtures reach the relevant loan or protection rejection with valid types, definite binding initialization and consumed exclusive temporaries; valid counterparts end dependent uses first, choose disjoint fields or establish matching protection on every path. A projected result ID does not make repeated invocations interchangeable: acquiring/transferring the exclusive argument must still pass owner/parent checks, and old results keep their ancestors active. Shared-only repetitions remain valid.

The outgoing descriptor exemption still needs no terminal cleanup-only suffix. Its exact immutable return operand remains live, contract-validated and subject to consumption checks. Projected tests accept later sibling access through an authorized ancestor but reject overlap, parent transfer and scope reentry. Other live descendants still prevent descriptor termination. Owner invalidation retains the outgoing loan. No incorrect acceptance was demonstrated in this review, and no additional ancestry or cleanup-sequence restriction was added. This is bounded executable evidence, not a general soundness proof.

During integration, a retained whole-destination borrow guard rejected valid `p.x = update(&mut p.y)`; the focused counterpart now passes after delegating conflict checking to exact regions. Raw tests reject writing y under x's protection and mixed/absent authorization at joins. Native unit-field addressing is kept within the owner allocation, including trailing unit fields. These are implementation corrections for the new slice, not demonstrated unsoundness in v0.8.

Any direct field borrow makes the entire owner addressable. Native field addresses use the same checked aligned layout offsets as field loads/stores; projected reborrows add that offset to the parent pointer. Direct writes update either the coherent owner slot or the existing scalar aggregate variables. Unit writes still evaluate the RHS and undergo semantic checks but store no payload. All-unit owners have addressable storage, and distinct unit fields may share physical addresses. Calls, moves and destructors observe current values in the same owner storage; there are no per-field allocations, ownership flags or runtime region tables. This remains an internal layout and ABI choice.

Source/CLI regressions and native execution cover disjoint loans and calls, exact projected returns, forwarding/mutual recursion, independent termination, protected disjoint RHS evaluation, full-width values and unit fields. Test-only native traces verify updated destructor payloads, unique whole-object cleanup, callee cleanup before return delivery and abort during cleanup preventing caller observation. The existing four CI jobs execute these tests on their supported hosts; neither workflow permissions nor dependencies change.

Local v0.9 validation on Windows x86-64 MSVC passed formatting, strict Clippy, all 194 production tests in debug and release with Rust 1.99.1, and all 194 with Rust 1.97.0. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. The Windows smoke script compiled and directly executed all fourteen examples: factorial returned 120, gcd 21 and the other twelve returned 42. Both new examples passed `check` and `ir`; the compiler reports `cernic 0.9.0`. Ubuntu WSL still has no `rustc`, `cargo` or `cc` on PATH, so Linux execution and its smoke script await hosted CI after operator publication. No hosted result is claimed for this branch.

Candidate boundaries are source syntax, resolved/typed operations, control flow with explicit ownership/access/cleanup information, and native lowering. These are responsibilities, not a fixed number or order of passes. Analyses may exchange information or iterate.

The IR should expose established places and projections, typed operations and adaptations, initialization, explicit transfer, reservation/activation, borrowed origins, control-flow edges, outgoing values and cleanup obligations. Preserve sufficient information for diagnostics and independent verification. Do not force the borrow checker to rediscover source syntax or a backend to infer why a coercion was valid. Conversely, do not freeze an elaborate IR hierarchy before a working slice needs it.

Use conservative static checks for supported features, extending precision through real programs. The meaning of [static safety and runtime state](../spec/memory.md#static-safety-and-runtime-state) and [conditional cleanup](../spec/execution.md#conditional-initialization-and-cleanup) belongs in the specification; implementation notes reference those rules rather than restate them.

The lab's recursive canonical trees, declaration registry, representation arenas, append-only universe and cloned transition state are replaceable. Reuse them only where they fit; no requirement for a production interner, runtime identity table, crate-per-analysis split or lab-specific budget system. The initial native backend selects Cranelift without coupling the general Cernic IR to its representation.

## Performance work

There are no accepted quantitative performance gates or measured compiler benchmarks. Measure equivalent semantics: checked arithmetic, cleanup, failure guarantees and allocation contracts must match the comparison. Runtime throughput/latency, allocations, peak memory, binary size, compile time and compiler memory are useful metrics; neither universal zero cost nor C speed is promised.

Preserve the practical workload families: numeric loops, binary decoding, container growth/clone/allocators, partial-failure cleanup, reservations/indexed assignment, concrete and erased callbacks, lending streams, specialization/constraint-heavy code, sharing, C callbacks and constant evaluation. Select workloads as features exist. Verify results and lifecycle traces before timing; record revision, target, host/toolchain, flags, allocator and inputs, keep setup separate and report variability. The old suggested warmup/sample counts are historical methodology, not mandatory gates.

Do not equate optional instrumentation/reference-machine state with unavoidable native overhead. Profile structural comparison, lookup, snapshots and code sharing before optimizing them. Extra representation optimization remains subordinate to correctness and practical need.

## Nested aggregate representation and focused review

Version 0.10 establishes all nominal IDs before resolving fields, then validates every dependency graph, including unused definitions. `aggregate.rs` memoizes dependency shapes and rejects cycles before recursive layout, component or destruction expansion. The same validation runs at the independent IR boundary. Nominal identity is preserved at each path component; no structural substitution is permitted.

`ProjectionPath` stores up to 64 resolved indices in a bounded value, with checked construction and concatenation. Empty means the whole referent. Semantic and IR projection checking share `projected_type`; native lowering interprets the validated path using relative child offsets. Region containment uses prefix inclusion and overlap uses either prefix direction. Derived references append their relative suffix to each actual parent's immediate path, preserving an empty suffix. Ancestor paths and capabilities remain separate and unchanged. The fixed point cannot grow unbounded paths; well-typed acyclic nominal graphs also bound every composed path by the root's validated depth.

The implementation budgets are 64 nominal dependency levels and projection steps, 1024 expanded primitive/unit components per type and per function's combined parameters/result, 4096 semantic subobjects per type (including its root), at most 4096 nominal types, and 65536 subobjects summed over all type expansions. Unit leaves count despite their absent machine payload. Checked shape arithmetic precedes enumeration. These budgets bound recursive traversal, scalar argument/scratch expansion and each owner's generated destruction sequence; they are compiler resource limits, not permanent language restrictions. Layout additionally uses checked arithmetic and a 1 MiB cap; the shared subobject budget already implies a smaller native extent for the current primitive alignments. Scratch return storage needs at most 8192 bytes. Whole-program work remains proportional to the input's functions and operations; no general compilation-time quota is claimed.

Nested `Construct` consumes every non-Copy field operand exactly once. Written initializer order is retained by internal place spills, including across later calls and short-circuit branches. Field declaration order controls representation only. Raw tests demonstrate rejection of duplicate child operands, reuse after transfer, abandoned child results and pending owned places at full-expression boundaries. Valid counterparts cover explicit moves and internal-place transport across CFG edges. This extends the primitive-only consumption rule; it is not an ownership exception.

Shared recursive `needs_drop` means custom destruction or a recursively destructible child. Cleanup elaboration, binding/IR validation and native effects use that predicate. A container without its own destructor still requires proper initialization, replacement and cleanup. The backend expands a bounded preorder sequence: outer custom call, then each field recursively in reverse declaration order. Receiver argument ranges select the current flattened child payload. Conditional cleanup tests the whole owner's flag before loading its payload or calling any destructor. No child flags, runtime destructor tables, loan metadata or ownership registries are emitted. Abort stops the remaining sequence, old-owner replacement installation and caller result delivery.

Native layouts recursively align each child and reserve its full finalized extent, including trailing padding. Flattened leaf offsets and immediate child offsets are distinct. Paths through intermediate references add offsets relative to that referent. One addressable owner slot supplies direct access, borrowed mutation, transfers and eventual destructor payloads. Internal ABI components follow recursive declaration order; unit payloads are omitted, owned returns retain caller scratch storage, and reference results retain the existing native pointer path. Unit-only aggregate instances still execute distinct semantic destructor obligations; minimum physical address storage is not semantic identity.

### Focused v0.10 authorization findings

No additional authorization defect was demonstrated. The previous invariants still constrain the deeper paths:

- Possible parent unions are not proof of authorization. Exclusive single consumption, descriptor termination restrictions and live ancestor retention prevent a joined set containing a parent and its live child from hiding the child. The raw fixture initializes both join alternatives so the rejection reaches descriptor authorization.
- Reexecuted exclusive roots conflict with surviving capabilities through owner access; reexecuted reborrows and projected calls conflict through their actual parents. Static instruction identity does not create a new permission. Shared-only repeated instances and nonoverlapping lifetimes remain valid. Cyclic derived capability graphs remain rejected.
- Projected calls always derive a child, including exclusive-to-exclusive calls; equal-capability unprojected returns preserve identity, and attenuation derives access. Actual argument paths compose with contract suffixes without exporting callee descriptor IDs.
- Signature validation independently requires contract presence exactly for reference results, a valid parameter index, borrowed input, valid nominal path, exact final referent identity and compatible capabilities. Reachable returns require every immediate possible region to equal the exact declared parameter/path.
- Protected paths and absence remain distinct alternatives at joins. Final writes require definite exact matching protection. Possible protection still blocks overlapping loans and whole-owner or descriptor invalidation.
- The outgoing scope-exit exemption remains limited to an already evaluated, exact-contract-validated return operand. Its liveness and full ancestry persist through subsequent operations. Owner invalidation uses the complete active set; scope reentry, descriptor reinitialization/movement and subsequent reference access retain their ordinary checks. Other live descendants still block parent termination. No terminal-cleanup-suffix restriction was necessary.

Hand-built tests in `tests/borrowing_ir.rs` exercise the existing projected authorization graphs both directly and embedded beneath one and two additional containment edges. Separate fixtures test intermediate aggregate reborrows, exact nominal aggregate returns, invalid paths, recursive graphs/budgets, nested consumption and inherited cleanup obligations. Source negatives also invoke the real `check` CLI. Native traces establish outer-first reverse-field depth-first cleanup, branch occupancy, pending construction, mutation, replacement, return cleanup, panic prefixes and zero-payload obligations. This is focused regression evidence, not a proof of general soundness.

Conservative boundaries remain: no predicate correlation, no arbitrary descriptor escape, no cyclic derivations, no partial ownership, no aggregate extraction/replacement through fields or references, no reference-containing aggregates and no recoverable partial construction. Possible-parent unions can reject otherwise feasible programs. The resource budgets also reject some finite valid shapes. A Linux run of this milestone remains subject to an available Linux toolchain/hosted CI; previous milestone results do not establish it.

### Local v0.10 validation

On Windows x86-64 MSVC, Rust 1.99.1 passed formatting, strict Clippy, and all 209 production tests in debug and release. Rust 1.97.0 passed all 209 production tests with the committed lockfile. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. The updated Windows smoke script built and directly executed all sixteen examples: factorial returned 120, gcd 21, and the other fourteen returned 42. Both nested examples passed `check` and `ir`; the CLI reports `cernic 0.10.0`. Ubuntu WSL has no `rustc`, `cargo` or `cc` on PATH; Linux native execution and the Linux smoke script remain unverified for this milestone. No hosted CI result is claimed.

## Fixed-size array representation and focused review

Version 0.11 adds `Type::Array(id)` and array referents beside nominal struct IDs. Separate structural metadata stores `(element Type, length)`. Parsing records bounded type annotations; semantic resolution establishes all nominal identities, recursively interns annotations and canonicalizes equivalent arrays. Independent validation rejects duplicate metadata entries as noncanonical and checks all element identities, references, cycles and budgets without trusting frontend interning. Since duplicates at every dependency level are rejected and the graph is acyclic, structural identity cannot diverge merely through duplicate inner IDs. Unused and zero-length definitions receive the same dependency checks.

The shared `Types` view feeds graph validation, projection typing, recursive destructibility, cleanup elaboration, raw IR validation and native lowering. Shape arithmetic uses checked multiplication for arrays and memoized dependency traversal before repeated vectors or cleanup sequences are generated. Zero-length arrays have zero components and one semantic subobject, but still depend on their element's valid type/depth. Actual elements count independently even when their flattened component sequence is empty. The prior budgets remain: 64 dependency levels/path steps, 1024 primitive/unit components per type, 4096 semantic subobjects per type, 65536 total expanded type subobjects and 1 MiB native layout. The combined nominal/structural table is capped at 4096 entries, and array length at 4095. Each signature parameter/result charges `max(1, expanded components)`, capped at 1024 combined units, so zero-component signatures cannot bypass bounded work. Existing parser expression limits also apply to initializer lists. These are implementation resource budgets, not language-level shape restrictions.

`ProjectionPath` now stores typed `Field(usize)` / `Index(usize)` steps. The bounded 64-slot representation is retained; on supported 64-bit hosts its storage grows from 520 to 1032 bytes because each step carries a discriminant. Paths retain canonical equality/ordering and checked concatenation. `projected_type` validates each kind and index against the reached type. Numeric equality between a field and index never grants interchangeable authority. Textual IR declares array metadata and displays typed paths; neither local IDs nor output formatting are stable interfaces.

`Array` construction uses the same explicit non-Copy consumption check as nominal `Construct`. Every owned initializer transfers once, including zero-component array values. Pending owned results cross CFG edges through existing internal places; full-expression checks prevent abandonment. The compiler's `is_copy` query describes supported copying, with array copying deferred; this does not amend accepted structural Copy semantics. Source diagnostics identify this limitation. Generic stores remain invalid for any recursively destructible owner, not just directly custom-destructible structs. The shared `needs_drop` predicate visits an array element type only when length is nonzero; generated destruction sequences still enumerate every actual instance in reverse index order.

`Length(place)` independently verifies an array type, named binding metadata, `u64` result, lexical availability and (for reference descriptors) definite initialized/unmoved state. Owned initialization is irrelevant to this operation. It has no reference use in the backward liveness domain, no referent authorization access and no native pointer load. Native lowering derives a constant from validated metadata. Ordinary indexed reads retain full initialization/loan checking. Source grammar permits only named bases (including parenthesized names); projected and arbitrary expression queries remain deferred. This implements the explicit user selection without permanently constraining future type-only queries.

### Focused v0.11 authorization review

The actual `reference_access` exemptions still operate on loan identities and ancestry, with immediate typed path containment and overlap checked separately. Possible parent sets are not definite authorization: exclusive single consumption and parent-descriptor termination restrictions prevent a joined `{parent, live child}` access set from hiding the child. Raw fixtures preserve definite initialization on both branches to reach that restriction. Repeated roots conflict through owner access; repeated reborrows and projected calls retain actual ancestors. Shared-only repetitions and disjoint/nonoverlapping lifetimes remain accepted. Scope reentry and owner invalidation never treat a repeated instruction/address as renewed authority.

The call-derived ancestry qualification is resolved by a typed ranking argument, not by path bounds alone. Every nonempty projected edge strictly descends the validated finite mixed aggregate dependency graph. Every unprojected call-derived edge strictly attenuates exclusive to shared capability. No validated edge can ascend a type graph or strengthen a shared capability. Thus a cycle containing a call-derived edge is impossible: descent cannot return to the original type, and attenuation cannot restore exclusivity. Equal-capability unprojected calls preserve identities and introduce no derived node. Remaining cycles consist of explicit unprojected reborrows and are rejected by the existing cyclic-derived-capability check. Zero-length arrays do not provide an exception: their dependencies are validated and they admit no index projection. Forwarding and recursive function calls are distinct from cyclic loan-parent relationships.

Exact indexed return contracts are independently checked for presence, parameter validity, borrowed inputs, typed path/bounds, final structural/nominal identity and capability compatibility. Caller composition appends the callee suffix to the actual argument's path. The outgoing scope-exit exception remains limited to the already evaluated exact-contract-validated operand. Its liveness, owner protection and ancestry persist through later operations; other live descendants continue restricting descriptor termination. No terminal-cleanup restriction or broader exception was needed.

Protected typed paths and absence remain distinct at joins; writes require exact definite discharge. Whole-owner and descriptor stability, live ancestor restrictions and conservative lack of predicate correlation remain. Independent fixtures run the previous authorization graphs as structural arrays and mixed array/nominal paths, covering joins, repeated sites, ancestry unions, indexed returns, protection and scope exit/reentry. Separate fixtures reject invalid/cyclic/noncanonical tables, wrong projection kinds and bounds, invalid signatures, duplicate/reused/abandoned construction values, missing cleanup and malformed length queries, with valid counterparts. Native programs exercise actual branch outcomes, full-width padded strides, coherent mutations, zero-component transfers and exact recursive destruction traces.

No additional authorization defect was demonstrated and no speculative loan-analysis change was made. Structural Copy implementation, general constant evaluation, dynamic indices, slices, partial ownership, reference-containing aggregates, broader `.len` queries and recoverable partial construction remain outside this milestone. This review supplies bounded evidence for the implemented subset, not a general memory-soundness proof.

### Local v0.11 validation

On Windows x86-64 MSVC, Rust 1.99.1 passed formatting, strict Clippy and all 224 production tests in debug and release. Rust 1.97.0 passed all 224 production tests with the locked dependency graph. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. The Windows smoke script built and directly executed all eighteen examples: factorial returned 120, gcd 21, and the other sixteen returned 42. Both array examples passed `check` and `ir`; the CLI reports `cernic 0.11.0`. Linux smoke-script syntax passed `bash -n`, but Ubuntu WSL has no `rustc`, `cargo` or `cc` on PATH, so Linux native execution and smoke results remain unverified. No hosted CI result is claimed for this milestone.


## Structural Copy capability implementation

Version 0.12 closes the temporary array-copy restriction. Provisional contextual `copy struct` is declaration metadata, not trusted capability evidence. After mixed graph validation and collection of all destructor associations, `aggregate::Capabilities` memoizes Copy and recursive destruction together with separate rules. Arrays require element Copy even at length zero, while destruction requires actual elements. Nominal Copy requires explicit opt-in, eligible fields and no destructor; ordinary nominal types remain non-Copy. Primitive/shared-reference and exclusive-reference capabilities remain distinct. No result depends on layout or machine component count. Existing depth, table, expansion, signature and layout budgets remain unchanged.

The checked frontend reuses the derived table for expression eligibility and internal-place loads. Cleanup and binding validation query the same destruction result. Independent IR validation reconstructs capabilities from raw declaration metadata after validating the graph; no frontend cache is accepted as proof. Invalid opt-ins fail even for unused types. Source diagnostics identify incompatible fields or custom destruction. The accepted structural Copy contract is unchanged; zero-length element derivation and provisional opt-in implement the approved rules. Size-based warnings remain deferred because the accepted contract makes them optional and size-independent eligibility mandatory.

Existing `Load`, `Field` and `ReadRef` now permit eligible whole or projected aggregate values. They retain distinct non-consuming read semantics, separate from `Move`, descriptor copying and borrowing. Every read requires exact typing and initialized access. Unique temporary consumption applies only to non-Copy capabilities, including exclusive descriptors and zero-component non-Copy arrays. An explicit move still vacates its source binding even if its resulting Copy temporary can subsequently be reused. Restricted receiver aggregate reads remain outside the current primitive-inspection boundary. Whole-owner assignment and occupancy rules, including self-move rejection, remain intact.

Lowering evaluates reads before saving their values in internal places, preserving snapshots across later initializer/argument mutations and CFG edges. Native aggregate reads recursively select scalar payload components from coherent source storage or current scalar variables. Projected reads use the subobject's component range and checked offset; projected references apply only relative suffixes. Owned copies do not alias their source. Padding and neighboring payloads are not read; unit components are omitted. Zero-component values still pass all semantic checks. Existing owned scratch returns, native reference-pointer returns and deterministic recursive cleanup remain unchanged.

### Focused v0.12 authorization review

No additional authorization defect was demonstrated, and the loan analyzer required no exemption or liveness changes. Generalized whole `Load` uses whole-owner read authorization; `Field` checks its complete typed region; `ReadRef` checks the complete relative region through the descriptor's actual possible origins. These are region reads, not separately authorized leaf reads or type-only length queries. Zero-payload reads take the same path. Shared overlap remains compatible; overlapping exclusive loans or descendants still reject the read, while disjoint projections remain available.

The existing `access.contains(other)` and ancestor exemptions still rely on exclusive descriptor non-Copy, single consumption, invalidation on move, and parent-termination restrictions with live descendants. Copy aggregates contain no references, so the new repeated Copy temporary uses cannot form or duplicate exclusive access sets. Shared descriptor copies retain their existing provenance. `ReadRef` keeps its source capability live through evaluation; its owned aggregate result does not retain any loan. Pending copied arguments are independent snapshots, while actual pending reference arguments still retain dependencies. Possible origin unions, repeated borrow/reborrow/projected call sites, dynamic scope instances and full ancestor retention therefore keep their previous constraints.

Copy creates no derived loan edge, so the v0.11 call-derived cycle qualification is unchanged: projected edges descend finite validated types, attenuation cannot restore exclusivity, and explicit unprojected derived cycles remain rejected. Exact return-origin validation, the narrow outgoing descriptor exemption and full owner-invalidation checks are unchanged. Destination protection and absence alternatives still require definite exact discharge. Copy reads may coexist with compatible protected RHS evaluation but cannot invalidate owners, retarget descriptors or bypass active loans.

Independent fixtures cover capability forgery, Copy/non-Copy temporary reuse (including zero components), direct and borrowed aggregate reads, invalid states and paths, overlapping/disjoint regions, retained ancestors, joins and protection, with valid counterparts. All previous focused scope, repeated-site and outgoing-return regressions remain. Source tests also invoke the real diagnostic CLI. Native tests exercise both branch outcomes, padded full-width payloads, relative references, independent mutation, snapshots across later mutations and short-circuit evaluation, cleanup before return delivery and unchanged destructor multiplicity. This is focused evidence for the supported subset, not a general memory-soundness proof. Conservative possible-origin joins, no predicate correlation, no partial ownership, no reference-containing aggregates and restricted receiver inspection remain.


### Local v0.12 validation

On Windows x86-64 MSVC, Rust 1.99.1 passed formatting, strict Clippy and all 237 production tests in debug and release. Rust 1.97.0 passed all 237 production tests with the locked dependency graph. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. The Windows smoke script built and directly executed all twenty examples: factorial returned 120, gcd 21, and the other eighteen returned 42. Both Copy examples passed `check`, `ir`, `ast` and `tokens`; the CLI reports `cernic 0.12.0`. The Linux smoke script passed `bash -n` after restoring LF line endings. Ubuntu WSL still has no `rustc`, `cargo` or `cc` on PATH; Linux native execution and hosted CI remain unverified for this milestone. No dependency, toolchain, workflow-policy or laboratory implementation change was required.

## Bounded required constants (v0.13)

`TypeAnnotation` stores structured named/reference/array syntax; array lengths and index projections share their source expression through `Arc`. The existing Pratt parser produces the same operator AST for runtime and required contexts. `Program.required_constants` records each outer required occurrence once; nested unsupported constructs remain inside the outer tree and are rejected. Complete static eligibility precedes a small primitive typing traversal that shares literal validation, operand selection, arithmetic classification and compatibility helpers with ordinary semantics. The smaller traversal avoids the runtime checker's large stack frames. Evaluation retains exact fixed-width variants and recorded widening sites, with separate checked final-integer conversion. See [the actual supported subset and budgets](../spec/constants.md#implemented-required-evaluation-v013).

Required occurrences are evaluated before annotations are interned and signatures, graph capabilities or projections are resolved. Spans cache occurrence results, not semantic identities; separate occurrences are always charged. Canonical arrays use exact element identity plus evaluated length. Projected places and contracts use existing typed `Index(usize)` steps. Source ASTs remain available for diagnostics/AST display but are absent from IR identity. The independent validator cannot prove how a source expression was evaluated: it continues validating resolved lengths, finite mixed graphs, bounds, signatures, exact origins, occupancy, Copy authorization, loans, protected destinations and cleanup. Raw IR has no unevaluated-expression trust channel.

### Focused authorization review

No new authorization defect was demonstrated. Equivalent indices reach the same region before protection or loan analysis; disjoint numeric siblings remain disjoint. All existing ancestor restrictions, possible-origin unions, repeated-site/scope-reentry checks, exact return contracts and outgoing-descriptor cleanup restrictions remain unchanged. Constant evaluation creates no loan, descriptor or additional capability. Copy still reads a fully authorized region and returns an independent value; final integer suitability grants no access authority. Owner invalidation still checks the complete active set. The prior call-derived-cycle and conservative-join qualifications continue to apply; this is focused regression evidence, not a general memory-soundness proof.

Native lowering and its arithmetic/pointer/owned-return conventions are unchanged. Evaluated lengths flow through existing bounded layouts and reverse-index destruction; evaluated projections use existing checked semantic offsets. No runtime length metadata, constant-index arithmetic or new runtime bounds check is emitted. The new examples and tests cover full-width padded Copy payloads, projected mutable returns, sibling loans, canonical conflicts/protection, state joins/reentry and cleanup with evaluated zero/nonzero lengths. Differential fixtures compare typed evaluator results and native checked operations, including widening and failures before widening. All existing independent IR regressions remain part of validation.

### Local v0.13 validation

Windows x86-64 MSVC with Rust 1.99.1 passed formatting, strict Clippy and all 248 production tests in debug and release. Rust 1.97.0 passed all 248 production tests with the locked dependency graph. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. Both constant examples passed `check`, `ir`, `ast` and `tokens`; version output is `cernic 0.13.0`. The Windows smoke script built and directly executed all twenty-two examples in isolated output paths: factorial returned 120, gcd 21, and the other twenty (including both new examples) returned 42. Near-limit valid trees also passed CLI `ast`; oversized and mixed-nesting regressions returned controlled diagnostics. Typed evaluator/native differential checks passed across all four integer widths, including short-circuiting, lossless widening and failures before widening; recursive cleanup traces matched expected destructor order and multiplicity.

The Linux smoke script passed `bash -n` and retains LF line endings. Ubuntu WSL has no `rustc`, `cargo` or `cc` on PATH, so Linux native execution and hosted CI remain unverified for v0.13. No dependency, toolchain, CI policy or laboratory implementation changed. The Cargo lockfile change is only the root package version. Structural Copy, native pointer returns and independent IR authorization remain unchanged.

## Named primitive constants and bitwise operations (v0.14)

The lexer/parser retain the Pratt grammar and existing resource guards while adding module constants/assertions and `& | ^ ~`. Prefix borrowing remains distinct. The AST retains declaration, name, annotation and initializer spans. Named initializer/assertion ASTs share expression storage; only other required contexts remain in the existing required-occurrence list. The parser caps named declarations before growing their collection.

Semantic processing first establishes the shared constant/function value namespace (types remain separate). `name_resolution.rs` is the single lexical value resolver for all ordinary and required uses. It assigns function-local binding identities in parameter/declaration order, respects initializer-before-binding visibility and nested scope restoration, and resolves function signature/contract names in parameter scope. The ordinary checker consumes these resolutions rather than running a competing name lookup. Required evaluation rejects identities resolved to runtime locals or parameters. All constant primitive annotations are resolved before dependency discovery; finite dependency validation and cached evaluation follow in `named_constants.rs`. Assertions and remaining required expressions then evaluate using resolved identities. Canonical annotation interning, mixed graph validation, signatures/contracts and ordinary body typing follow as before.

`NamedConstant` retains name, declaration span, exact type and typed `ConstValue`; vector positions are compilation-local declaration IDs. Ordinary checked uses record `Resolution::Constant(id)`. Lowering consumes the checked ID/value and existing widening records, emits an existing typed `Const`, and never resolves a name again. Declarations/assertions create no IR functions, global storage, runtime lookup, places or cleanup obligations. Required results continue to identify arrays by exact element/length and projections by typed numeric steps, never by declaration identity. Equivalent named indices therefore conflict exactly as equivalent literal indices; sibling disjointness, retained ancestors, exact return-origin validation, Copy and deterministic cleanup are unchanged.

The dependency graph is discovered over complete eligible initializer trees, including skipped logical operands. Iterative three-colour DFS validates every graph edge before any initializer executes, with source-order root traversal and source-order edges for deterministic diagnostics/evaluation. Cycle diagnostics show the relevant declaration and up to sixteen path names plus the closing edge. Each declaration evaluates once in dependency order. Explicit node/edge caps and the shared budget prevent recursive dependency stacks, repeated expansion and exponential shared-dependency execution. [Constants](../spec/constants.md#named-primitive-constants-and-assertions-v014) records exact accounting units and limits.

Runtime and constant primitive typing share literal, established operand selection and adaptation policy. Strict bitwise operand matching is separate from arithmetic widening; completed results can widen at an approved destination. The evaluator executes exact-width Rust integer bitwise operations. Typed IR adds complement and three eager binary variants; independent validation checks supported integer operands, identical binary types, exact result types and existing definition/ownership rules. Cranelift emits `bnot`, `band`, `bor` and `bxor`, with existing ordered operand saving and no bitwise overflow branches. Arithmetic checks, native pointer/owned returns and static loan/cleanup machinery are unchanged. Required evaluation and ordinary native execution remain distinct; no optional folding was added.

Regression coverage includes declaration/type/namespace errors, forward and shadowed identities, unused/skipped cycles, assertions, cached-reference charging, graph boundaries and cumulative exhaustion, canonical aliases/contracts, place-operation rejection, precedence/tokenization, malformed independent IR and native full-width parity. Native order tests prove both bitwise operands execute in source order even across nested short-circuit CFGs. Destruction tracing verifies constant-derived shapes/projections add no cleanup obligations. This focused evidence does not establish a general soundness proof; shared helper bugs remain possible and Linux/hosted validation must be reported separately.

### Local v0.14 verification

The initial working tree was clean on main at d6cfeb8 (v0.13.0), matching origin/main. Hosted run 25 passed all four baseline jobs. Baseline Windows formatting, strict Clippy and all 248 production tests passed in debug, release and Rust 1.97.0 before implementation.

Final Windows x86-64 MSVC checks with Rust 1.99.1 passed formatting, strict Clippy and all 263 production tests in debug and release; Rust 1.97.0 passed the same 263 tests with locked dependencies. Fifteen new named test functions cover this milestone. The unchanged laboratory passed formatting, strict Clippy and all 170 tests in debug and release. Both existing and new resource tests passed, including a 4096-declaration chain through CLI check/AST output, rejection at 4097, 16384 accepted written edges and the next edge-group rejection, large shared diamonds, cumulative parsing/evaluation exhaustion, and exact cache-hit accounting. No verifier or test protection was weakened.

The CLI reports cernic 0.14.0. The named_constants example needs no semantic adaptation from the approved program and passed check, ir, ast and tokens. The Windows smoke script built and directly executed all twenty-three examples in isolated temporary output paths: factorial returned 120, gcd 21, and the other twenty-one returned 42. Native parity checks compare full-width bitwise results, and order/cleanup traces passed. The Linux smoke script retained LF endings and passed bash -n. Ubuntu WSL lacks rustc, cargo and cc on PATH, so Linux native execution and hosted v0.14 CI remain unverified. No dependencies, Rust/MSRV versions, CI matrix/security configuration, laboratory implementation or accepted Copy contract changed; Cargo.lock changes only the root package version.


## Aggregate constant materialization (v0.15)

Nominal identities and destructor associations now precede a single mixed prerequisite graph. Constant nodes depend on their annotation shapes, required lengths, named values and constructed shapes; nominal shape nodes depend on field annotations and their required values. Complete eligible expression trees contribute dependencies, including skipped branches and zero-count initializers. Iterative deterministic three-colour traversal rejects value, mixed and by-value cycles before evaluation. Ready nodes form canonical types or evaluate constants once; assertions, remaining required contexts, signatures and ordinary bodies follow. Lexically resolved value identities remain authoritative, including shadowing.

`aggregate::Capabilities` derives materialization independently from Copy and destruction. References and recursively custom-destructible types are ineligible even through zero-length arrays. `constant_values::ValueArena` stores immutable typed aggregate children behind compilation-local handles. Canonical exact types and cached values are shared compiler data, never runtime storage. Constant projections select children without Copy. The checker records each ordinary materialization's typed value and resolved constant/path; lowering consumes those records without resolving source names again.

Fresh recursive existing `Const`, `Construct` and `Array` instructions materialize only the selected value. The resulting owner uses existing movement, borrowing, assignment, return and cleanup machinery. No global declaration owner, static promotion, new aggregate IR operation or native calling convention is introduced. Independent IR validation continues to reconstruct graph capabilities and verify exact shapes/types, definitions, ownership consumption, loans and cleanup. New malformed fixtures cover reused non-Copy construction values, missing/wrong fields and elements, wrong types and undefined inputs, alongside valid Unit and independent non-Copy owners. The native backend and pointer-return implementation are unchanged.

Positive repetition evaluates its initializer once, saves the Copy value, and supplies existing Copy loads to array construction. Zero repetition uses a literal-false branch to a validation-only initializer arm; the other branch constructs the empty array. The validation arm ends in an isolated self-loop and cannot join the executed continuation. This retains existing static initialization, movement, borrowing and protected-destination checks within that arm without propagating executed effects into the continuation. Actual calls, moves, loans and cleanup never execute there. Liveness remains path-based: a descriptor used only on the executed continuation need not be live in the alternative validation arm. Tests cover conflicts within the initializer and protected destinations, plus native movement and destruction counterparts. This explicit unreachable-CFG technique is an implementation compromise, not a new language control-flow rule.

Other compromises are bounded whole-graph capability refreshes when the formed type table changes, rather than a new incremental capability engine, and separate aggregate/primitive helper frames to preserve existing CLI nesting limits on Windows. Required nested indices and repetition counts are prepared as their own required contexts before selective initializer execution; skipped branches still receive their required type and bounds checks. Calls remain ineligible in required evaluation. The approved provisional `()` syntax produces the existing Unit value, with no tuple syntax, Unit equality or conversion changes.

All old parser, evaluator and shape limits remain. Separate checked budgets bound mixed prerequisites, type-formation scans, stored/expanded values, every declared result (including aliases), runtime materialization/repetition and generated IR. [Exact units and limits](../spec/constants.md#aggregate-resource-accounting) explain cache and sharing charges. Resource exhaustion retains a source span and a normal diagnostic, including during lowering. Boundary tests retain previous graph/AST/cache cases and add compact shared aggregates, repeated aliases/materializations, formation work and generated IR exhaustion. No resource-boundary failure is accepted as a process panic.


### Local v0.15 verification

The clean baseline was main at 25137cc8a43b7e65b430466c0c123e58ce4e800e, matching the v0.14.0 release tag. Hosted baseline run 27 passed all four jobs. Fresh Windows baseline checks passed formatting, strict Clippy and all 263 production tests in debug, release and Rust 1.97.0. The unchanged laboratory passed formatting, strict Clippy and 170 tests in both profiles; all 23 baseline examples returned their expected statuses.

Final Windows x86-64 MSVC checks with Rust 1.99.1 passed formatting, strict Clippy and all 290 production tests in debug and release. Rust 1.97.0 passed the same 290 tests with locked dependencies. Twenty-seven test functions were added, including parser/typing/constant/IR/native Unit coverage, independent malformed IR, source-aware CLI rejection, bounded expansion and cleanup traces. The unchanged laboratory again passed formatting, strict Clippy and all 170 tests in debug and release. During development, retained CLI boundary tests exposed enlarged recursive stack frames; splitting aggregate and primitive helpers restored those existing limits without relaxing checks. Final near-limit and exhaustion regressions pass.

The CLI reports cernic 0.15.0; the new example passes check, tokens, ast and ir and executes with status 42. The Windows smoke script passes all 24 examples: factorial returns 120, gcd 21 and the other 22 return 42. Its initial invocation was blocked by local PowerShell execution policy; running the repository script with a process-local ExecutionPolicy Bypass completed with exit 0. The Linux script retains LF and passes bash -n in Ubuntu WSL. WSL has no rustc, cargo or cc on PATH, so Linux native execution remains unverified. Hosted v0.15 CI and independent static approval are separate pending release gates.

No dependencies, toolchain/MSRV, CI workflows, laboratory implementation, native backend or accepted structural Copy contract changed. Cargo.lock changes only the root package version; smoke-script changes update the expected version and example list. This is regression evidence for the implemented subset, not a general soundness proof.

### v0.15 corrective resource handling

Recursive expression dispatch and recursive lexical control flow use separate helpers from heavyweight place operations. Inline projection paths make IR instruction temporaries large; keeping all expression variants in a recursive match previously retained those temporaries at every debug stack level. Dedicated call, array, struct, repetition, arithmetic and short-circuit helpers preserve evaluation order and saved intermediate values. Dispatch propagates a single result, and nonrecursive emission/widening helpers keep large instruction temporaries off recurring frames. Semantic checking uses the same separation for aggregate/place operations, operand-type discovery and short-circuit checking. Parser nesting 64, AST depth 128 and all expression-node limits remain unchanged; no larger stack or optimization setting is required.

`tests/lowering_limits.rs` runs the actual compiler executable for `check` and `ir`, and native execution on supported hosts. Regressions include the original 16 nested zero repetitions and 32 nested calls, positive/mixed repetition, aggregate construction, grouping, short-circuit evaluation, near-limit calls and 60 scopes combined with 127-term expressions. Excessive inputs must report the intended resource diagnostic with exit status 1. Profile-specific test runs exercise debug, release and MSRV compiler executables, rather than relying on test-thread stacks.

A compilation-wide instruction budget now travels from raw lowering into cleanup. Scope-entry emission uses the same charged path as other effects. Cleanup preflights its exact additions from converged binding state before allocating replacement instruction lists; `check` uses the same reservation before loan analysis for each function. Reservation and emission share cleanup selection and ordering, preserving destruction multiplicity, conditional cleanup and return cleanup. Tests cover the 100-function expansion rejection, smaller accepted counterparts, exact remaining budget across functions, overflow-safe counters and final retained instruction counts. See the [accounting definition](../spec/constants.md#aggregate-resource-accounting) for transfers, kind replacements, validation arms and excluded terminators. The preflight adds a binding-state traversal and does not bound the cost of obtaining converged facts; dense CFG performance remains a separate consideration. Local verification does not constitute independent approval or hosted v0.15 CI evidence.

After the corrective pass, local Windows x86-64 MSVC verification passed all 301 production tests in development-toolchain debug/release and Rust 1.97.0 debug, production formatting/strict Clippy, laboratory formatting/strict Clippy and all 170 laboratory tests in each profile, and the 24-example Windows smoke script. The original nested zero-count and ordinary-call CLI regressions pass in all three production test configurations and execute natively with result 42. The 100-function cleanup expansion now reports the generated-IR limit with exit status 1; direct lowering of the 92-function counterpart validates 259349 instructions, while 93 functions reject. The separate dense probe with 256 owners and 1024 conditional returns also rejected at the budget, but took approximately 49 seconds in debug mode on this host. That observation remains a performance limitation, not a universal runtime bound. WSL lacks Rust and a C linker, so Linux native execution and hosted v0.15 verification remain pending.

### v0.15 combined projection nesting correction

The first corrective pass reduced expression dispatch frames, but semantic field resolution and constant-root inspection still recursed once per projection. Those frames composed with calls, repetition and lexical scopes: 60 calls around 60 fields overflowed development and MSRV debug executables despite an AST of 121 nodes/depth 121. On Windows x86-64 MSVC, development-debug assembly measured 13896 bytes for `Checker::field` and 9712 for `Checker::constant_value` before this correction.

Ordinary projection inspection now collects at most 64 field/index components into a heap-backed vector, resolves the base once and processes components from base to leaf. Constant classification checks the resolved base identity before selecting cached values; runtime places retain separate local/reference resolution, permissions and checked path records. Grouping is transparent to place classification. Both paths use the existing exact field/index resolver and checked path construction. The resulting nonrecursive frames measured 11088 and 9712 bytes respectively; the correction removes their accumulation rather than relying on small frames alone. Lowering already consumes the checked paths without retraversing projection prefixes.

Required expression typing, established-type discovery and evaluation likewise process contiguous projection/grouping chains iteratively. A deep named-constant projection combined with arithmetic exposed a further debug overflow during this pass. Required traversal retains grouping nodes, their type/widening records and the original preorder execution charges, then selects children in base-to-leaf order. Its temporary list is bounded by the existing AST depth 128 and projection depth 64; it does not merge compile-time selection with runtime place authorization. Index/count preparation and lexical resolution remain unchanged. A further valid probe with 60 required constructors enclosing 60 arithmetic operations exposed accumulation of the required type checker's 6240-byte dispatch frame. Primitive, unary and binary typing now use separate helpers, preserving their existing traversal, adaptation and record order while keeping variant temporaries out of recursive dispatch; the measured dispatch frame is now 528 bytes.

Calls, groups outside projection chains, unary/binary expressions, short circuit, aggregate constructors, repetitions and lexical control flow retain their existing recursive helpers. The parser, AST, node, aggregate and projection limits are unchanged. `tests/lowering_limits.rs` exercises the actual CLI for the reported call/repetition/scope combinations, a deterministic mixed-boundary matrix, field/index mixtures, owned/borrowed/constant bases, projected non-Copy materialization, shadowing, full-width payloads, required construction/projection and invalid counterparts. AST node/depth measurements distinguish valid matrix entries from excessive inputs. Native cases invoke the affected functions and observe repetition execution counts. A required-evaluator unit test checks grouping visit charges, child selection and widening. These tests provide combined-boundary regression evidence, not a universal host-stack safety proof.

After the second corrective pass, fresh Windows x86-64 MSVC checks passed production formatting, strict Clippy and all 309 tests with Rust 1.99.1 debug/release and Rust 1.97.0 debug. The unchanged laboratory passed formatting, strict Clippy and all 170 tests per profile. The Windows smoke script passed all 24 examples, including aggregate constants returning 42. The exact 60-call/60-field source passes `check`, `ir`, `ast` and `tokens` with all three compiler configurations; the persistent native counterparts actually call the affected functions. All original F01 and F02 regressions remain passing. Linux native execution remains unavailable because WSL lacks Rust and a C linker; the Linux script passes `bash -n`. Focused independent approval and hosted v0.15 CI remain pending.


## Explicit aggregate defaults (v0.16)

`ast::FieldDeclaration` separates optional required initializers from function
parameters. Required parsing retains shared node/depth budgets. The parser recognizes
empty constructions without consuming empty conditional/loop bodies; delimited
expressions restore ordinary construction parsing. The shared lexical resolver visits
defaults in module scope before visiting function scopes. Field names introduce no
value bindings.

`named_constants` assigns each default the pair `(nominal ID, field index)` and a
bounded prerequisite node. Nominal IDs and destructor associations still precede
complete type formation. Shape nodes depend only on field annotations. Default nodes
depend on their own field annotation and conservative expression prerequisites;
constructor discovery adds edges for omitted defaults only. Constants, shapes and
defaults share one deterministic iterative DFS. Each node executes once in postorder,
so the D08 explicit override case forms the shape, evaluates the constant, and then
evaluates the default. The omitted counterpart has a real cycle. All default nodes
are visited even if no runtime construction uses them.

Each default receives the declared field type as evaluation context and checks that
type's materialization capability, independently of the enclosing struct and Copy.
`Prepared.defaults` and `CheckedProgram.defaults` retain typed immutable values keyed
by exact field identity. They share the existing value arena and declared-result
budget with constants. Capability refresh still occurs only when the type table
changes; defaults introduce no incremental capability engine or source expansion.

Both ordinary semantic checking and required typing record a `ConstructionPlan`:
exact nominal identity plus ordered `(field index, initializer)` entries. Explicit
entries index the checked source initializers in written order. Omitted entries
contain cached typed values in declaration order. Plans are complete and have one
entry per field. Required execution evaluates explicit entries and uses cached
omissions; ordinary lowering evaluates/saves explicit values, materializes/saves
omitted values, and then sorts field positions for the existing complete `Construct`
instruction. Lowering does not resolve names, choose omissions or evaluate defaults.
There is no default-specific IR operation or declaration storage.

Existing `Const`, `Construct` and `Array` operations create independent runtime
owners. Independent IR validation still requires exact complete initialization,
available compatible operands, permitted Copy and linear non-Copy consumption.
Cleanup, loans, destination protection, native aggregate conventions and pointer
returns are unchanged. A default on an eligible field of a custom-destructor owner
does not remove or add that owner's destruction obligations.

[Default accounting](../spec/constants.md#default-resource-accounting) specifies the
new 4096-default cap and shared charges. Counters are charged before graph insertion,
plan completion or value/IR expansion as applicable. Existing aggregate bounds limit
individual child vectors. Cache sharing does not exempt containing constructions,
declared aliases or runtime uses from expanded accounting. The current diagnostic
name `expanded declared constant values` intentionally covers both constant and
default results. Raw lowering and exact cleanup reservation still share the same
instruction budget; terminators remain excluded as previously documented.

Remaining compromises are bounded whole-graph capability refreshes, separate ordinary
and required typing paths, temporary preservation before canonical field assembly,
and the existing zero-repetition validation arm. Dependency traversal is iterative;
parser, typing, aggregate materialization and some expression lowering still use
bounded recursive paths and split helper frames. Tests exercise actual executable
stacks with defaults and retained v0.15 combined-boundary cases. This is regression
evidence, not a general stack-safety or resource-consumption proof.

### v0.16 regression evidence

The baseline is clean `main` at `b9951a63c2c5f6440cf7144a05d94ed38e2c9241`, matching
`v0.15.0`; all four jobs succeeded in [hosted run 29](https://github.com/cernic-lang/cernic/actions/runs/49693195672).
Earlier v0.15 sections above record evidence at their respective implementation stages.
The final v0.15 baseline has 309 production tests, 170 laboratory tests per profile
and 24 native examples.

`tests/aggregate_defaults.rs` tests D08 acceptance/cycles, forward mixed prerequisites,
skipped-expression edges, declaration-context shadowing, exact cached identities,
mandatory unused evaluation, complete plans and explicit override suppression.
Resource fixtures accept 4096 defaults and reject 4097; 255 combined 1025-subobject
results fit while 256 reject; 63 large runtime defaults fit while 64 reject, and 64
explicit Copy overrides fit. Seven batches of 128 constructions with 32 omitted
fields fit the edge budget; eight reject. A 1001-default chain resolves iteratively.
A heavy default used by 1000 required constructions fits because its source is not
reevaluated. Stored-value, expanded-construction, shared parsing/work, generated-IR
and cleanup exhaustion fixtures require normal diagnostics and CLI status 1.

Combined CLI fixtures include 61 aggregate levels and 61 projections, 60 ordinary
calls, 63 grouped default expressions, 127-term arithmetic and 20 nested calls with
aggregate/repetition construction. Excessive counterparts reject through existing
limits. Tests invoke `check` and `ir`, and native counterparts execute the affected
paths. Default and explicit constructions produce identical destructor traces;
written calls trace `2,1` before reverse-field cleanup `2,1`. Zero repetition with a
destructor-bearing argument executes no initializer, while positive repetition drops
its argument exactly once. Full-width native comparisons precede small exit codes.
The new example uses the approved program without semantic adaptation and returns 42.

Independent v0.16 approval and hosted CI remain separate pending gates.


Final local Windows verification for v0.16 passed production formatting and strict
Clippy, and **341 production tests** in Rust 1.99.1 debug/release and Rust 1.97.0 debug
(309 baseline plus 30 default integration tests and two native destructor trace tests).
The unchanged laboratory passed formatting, strict Clippy and 170 tests per profile.
The Windows smoke script built and executed all 25 examples; aggregate defaults
returned 42, factorial 120, gcd 21, and every other example 42. The CLI reports
`cernic 0.16.0`; the defaults example passes all four inspection/check commands in
persistent tests. Linux script syntax is checked separately; local WSL lacks Rust
and the C linker, so Linux native execution is unavailable. These local results do
not establish hosted v0.16 CI or independent release approval.

## Immutable static storage (v0.17)

Dedicated AST declarations become separate bounded prerequisite nodes. Module resolution
assigns `StaticId` identities; every required use of a static as a value rejects before
evaluation. Static tasks depend on their annotation and conservative expression inputs,
including precise omitted defaults, but no other task depends on a static value.
All initializers execute once using the existing typed evaluator/arena and shared budgets.
`EvaluatedStatic` separates evaluation results from named constants; the checked program
retains module-level `StaticData`, not local owners.

`ReturnOrigin::Parameter` and `ReturnOrigin::Static` replace parameter-only signature
origins. Static borrows resolve their base identity first, then iterate bounded canonical
field/index paths. `StaticRef` has only shared authorization, no local-place operand and
no owner initialization effect. Exact signature validation is shared with the independent
IR validator. The loan analyzer adds a persistent root variant alongside local owners
and incoming parameters. Static-origin calls create shared root capabilities without
indexing a nonexistent input; borrowed-input calls keep ordinary provenance/ancestor
transfer. Descriptor liveness, parent termination, possible-origin joins, local owner
invalidation and the outgoing-return exemption remain unchanged.

IR initializers use flat typed preorder nodes, with child arity established by validated
nominal/array types. Independent iterative traversal verifies exact root/child types,
complete initialization, representable primitive values, recursive eligibility and
bounds. Evaluator arena handles, alias edges, cyclic initializer graphs and arbitrary
Boolean bit patterns are not representable in this IR. Raw integer-as-Boolean values
are rejected. Static IDs must match declaration positions; names are unique among
statics and functions. Every body still passes existing structural, operand, ownership,
cleanup and loan validation before native emission.

`native_layout.rs` extracts the existing owner layout routine without a second layout
algorithm. Native data encoding walks the flat semantic values against that routine's
primitive offsets, writes exact target-endian payloads into a precharged zero-filled
buffer, and emits one private non-writable data object per declaration. References use
Cranelift data symbols and relocations. No local static slots, runtime initialization,
guards, occupancy flags, allocation or shutdown destruction are generated.

The [static accounting contract](../spec/constants.md#static-resource-accounting) defines
4096 static nodes and 1 MiB of cumulative physical data. These complement the unchanged
required evaluation, expanded values, type/layout and instruction budgets. Source and
independent IR checks both enforce physical extent before backend encoding. Borrowing
pays instruction work but not fresh owner materialization. Cleanup preflight and its
shared compilation budget are unchanged.

The flat IR intentionally expands shared compiler values once per declaration, bounded
by declared-result accounting. It avoids unsafe/unvalidated arena handles at the module
boundary and makes serialization iterative. Existing aggregate layout, expression and
parser helpers remain bounded recursive paths; capability refreshes remain whole-graph.
Combined executable tests exercise static initialization, projections and forwarding
with retained parser/AST limits. These choices are not a universal stack, time, memory
or soundness proof.

### v0.17 verification evidence

The clean baseline is `main` at `8b0f68dc43431c736e7fe34201d57248f00b53c5`, matching
`v0.16.0`. All four jobs passed in [hosted run 31](https://github.com/cernic-lang/cernic/actions/runs/49721717791).
Fresh local baseline checks passed 341 production tests in development debug/release
and MSRV debug, 170 laboratory tests in each profile, formatting/strict Clippy and
25 Windows native smoke examples.

`tests/immutable_statics.rs` covers declaration context, exact identities and origins,
required evaluation, forbidden operations, Copy reads, scopes/loops, parent retention,
resource boundaries and actual compiler-executable combined nesting. `tests/static_ir.rs`
constructs/mutates raw data and reference operations independently of source acceptance.
`tests/static_native.rs` inspects actual object payloads, alignment, private symbols and
relocations, verifies linked-image non-writable storage, and executes pointer loads.
Native destructor tracing verifies reverse local cleanup before static-reference delivery
and no delivery after cleanup panic. Existing ownership, stack and cleanup-budget tests
remain applicable. The subsequent independent review approved v0.17, and all four jobs
passed in [hosted run 33](https://github.com/cernic-lang/cernic/actions/runs/49859319350).
The release tag `v0.17.0` peels to `a3b83660a4c4daaccddad298af452e3e5098fed9`.

The completed local implementation passes formatting and strict Clippy, with 379
production tests in development debug, development release and Rust 1.97.0 debug
(341 baseline plus 38 new test functions). The unchanged laboratory passes formatting,
strict Clippy and 170 tests per profile. All 26 Windows smoke examples execute with
their expected statuses, including immutable statics returning 42. The README example
also returns 42; its documented build/check/run commands and 86 local links/anchors
across the changed documentation are verified. The CLI reports `cernic 0.17.0`.
Linux smoke syntax passes, but local Ubuntu WSL has no `rustc`, `cargo` or `cc`, so
Linux native execution remains unverified locally; hosted verification is recorded above.


## Checked runtime array indexing (v0.18)

The approved baseline is main `b658a3d4c426beb2e57d0b75b0ea9a6a25276641`, preserving
the governance commit after the v0.17 release. No dependency, toolchain or CI matrix change
is required. `examples/runtime_indexing.cernic` fills an array through an exclusive descriptor
and sums it through a shared descriptor, returning 42.

### Classification and lowering

The parser retains ordinary index candidates separately from mandatory required expressions.
Candidates use the existing bounded required parser envelope so previously valid large constant
indices still parse. After lexical resolution, iterative postorder classification caches each
node's mode. There is no catch-and-fallback evaluation. Required candidates and nested required
subindices evaluate normally; runtime indices and their enclosing ordinary expressions receive
the existing 512-node check. Required candidate parsing still shares the cumulative 262144 work
cap. Repetition counts and return-contract paths never become ordinary candidates.

Semantic records retain typed root identities and bounded mixed paths. Recursive runtime-index
checking/lowering dispatches separately from heavyweight place-expression helpers: native debug
stack probes exposed large per-variant frames when nested indices traversed those helpers.
The dedicated dispatch preserves all parser/AST limits without enlarged stacks or optimization
changes. Parsing, ordinary expression checking/lowering and established layout still contain
bounded recursion; path collection, classification and checked-state propagation are iterative.

### Transient checked access IR

Each function has an `AccessPlan` table: originating place and at most 64 fixed/runtime steps.
`BeginIndexed` starts selection; ordered `CheckIndex` instructions identify the next dynamic
step and its integer operand. Array identity, length, selected type and stride derive from the
validated root/path rather than caller-supplied check claims. `ReadIndexed` consumes complete
selection, or `ProtectIndexed` establishes a destination consumed once by `WriteIndexed`.
Tokens are not ordinary Values, references, owners or parameters. Each plan has exactly one
static begin site, which can execute afresh on loop iterations after consumption.

Independent validation checks every plan, operand availability/type, selected Copy eligibility,
write permission and result type. Sparse CFG state must agree exactly at joins; missing,
repeated, unrelated or incomplete checks, invalidated roots, reuse, full-expression escape and
return escape reject. Non-completing zero-count validation arms retain their ordinary static
checks and cannot affect the executed continuation. The source `check` pipeline also checks
token state before ownership and loan analysis; validated raw IR repeats these checks.

For binding/loan analysis only, checked operations project onto existing region effects using
the fixed prefix before the first dynamic step. This bounded analysis view retains CFG, spans,
result/operand identities and instruction positions; it does not replace typed IR or reach the
backend. Reads, liveness, possible origins, retained ancestors and protected writes reuse the
existing analyses. Cleanup transfers use the same protection effects. Selected types and exact
checked destinations remain independently validated on the original IR.

During index evaluation only numeric offsets are retained. Root lifetime/descriptor identity
cannot change, and reference origins remain live through the eventual access. After all checks,
a write captures the exact native pointer before its RHS. Ordinary element mutation during
index evaluation remains subject to normal authorization; it cannot change array shape or root
identity. Protection then blocks conflicting RHS effects while permitting compatible reads.

### Native storage and resource boundaries

Indexed owners use the existing addressable slots, marked before function emission. All reads,
writes, copies, moves, argument/return transfers and destructor observations use that coherent
representation. Restricted receiver ABI inputs initialize slots as well. Fixed offsets and
runtime strides use `native_layout`; no parallel layout algorithm or general pointer operation
is introduced. Signed 32-bit indices sign-extend, unsigned 32-bit indices zero-extend, and 64-bit
indices remain full width. An unsigned comparison against the length rejects negative signed
values as well as positive overflow before offset arithmetic or payload access.

All prior numerical limits remain unchanged. Each new IR operation uses the shared 262144
instruction-emission budget, including validation arms; cleanup preflight reservations and
transfer/substitution/removal accounting remain unchanged. Terminators remain outside the
ordinary instruction metric. Independent validation also caps final retained instructions.
Plans are bounded by their unique begin instructions and 64 path steps. Exact check/result types
are reconstructed within that bound. Classification work is linear in the bounded candidate AST;
ordinary node checks include nested runtime indices but omit separately required subindices.

A new per-function cap of **262144 checked-destination analysis units** bounds sparse state
and active-state inspection work. Charge one unit for each active plan retained at a reached
block entry, each active plan inspected by another instruction, and each traversed scope ancestor
in invalidation checking. Charge with checked arithmetic before state cloning or bulk inspection;
rejected charges leave the counter unchanged. Empty states consume no entries; block headers and
transient working copies are separate. This avoids a dense plan-count times block-count allocation
and controls both pathological raw CFG state growth and repeated active-plan scanning.

Native expansion has no switch/unrolling proportional to array length: one check emits at most
two additional panic/continuation blocks and fixed-width arithmetic; one read expands to at most
1024 primitive components under the existing type limit. Paths have at most 64 steps. Two native
variables retain offset/pointer state per plan; one addressable slot per indexed owner uses the
existing per-object 1 MiB layout bound. These protections bound these expansion factors, not total
compiler memory/time, native code size or process stack use. Dense CFG and large native programs
can still be expensive. No universal resource or stack-safety proof is claimed.


### v0.18 local verification evidence

Fresh Windows x86-64 MSVC verification passes production formatting, strict Clippy and
413 tests in Rust 1.99.1 debug/release and Rust 1.97.0 debug (379 baseline plus 34 new
functions: 20 source/CLI tests, nine malformed-IR tests, four native trace tests and one
checked-accounting test). Existing stack, static-data and cleanup-budget regressions pass.
Sixty nested runtime indices and combined nominal paths/calls execute through actual compiler
executables in all three profiles. Native traces establish ordered exactly-once evaluation,
earlier bounds failure suppressing later indices/RHS, Unit assignment effects and coherent
destructor payloads. The static runtime-borrow regression and positive static-borrow call
argument counterpart preserve the distinction between transient indexing and persistent loans.

The unchanged laboratory passes formatting, strict Clippy and 170 tests in each profile.
All 27 Windows native smoke examples pass, including runtime indexing returning 42.
Independent CLI probes run check/tokens/ast/ir/native execution on Copy static aggregates,
index-time element mutation, projected static subarrays and the exact README example in all
three compiler configurations; valid native results are 42 and descriptor invalidation rejects
with exit 1. Each executable reports `cernic 0.18.0`. The 105 local documentation links/anchors
check successfully. Linux smoke syntax passes in WSL, but Linux native execution is unavailable
locally because WSL has no Rust or C toolchain. Independent v0.18 approval and hosted CI are
separate release gates; these local results do not claim either has passed.


## Integer types and explicit conversions (v0.19)

`integer.rs` centralizes widths, signedness, mathematical ranges and conversion
policy. Semantic Type/Referent identities and evaluator variants stay distinct for
all eight integers. Strict range inclusion defines implicit widening, separately
from exact identity. Required and ordinary typing preserve established operands
before result adaptation. Dedicated Convert AST nodes carry a typed policy and a
destination name resolved in type context. Operands receive no destination context.

Lowering evaluates once, then emits `Convert { value, destination, policy }`, separate
from infallible Widen. Independent validation checks operand availability, integer
eligibility and exact result/destination identity. Constants/static values use the
same range metadata while preserving independent shape and ownership validation.
Integer results carry no loan or owned resource. Existing intermediate saving,
argument order, cleanup and protected runtime-index access remain unchanged.

Required conversion uses i128 mathematical values, sufficient for every supported
integer, while arithmetic retains exact-width checked operations. Native conversions
extend with source signedness to 64 bits, compare applicable bounds with source
signedness, and check/clamp before reduction. Wrapping preserves sign extension
of negative narrow sources. At most two range predicates/failure branches are emitted.
Native 8/16-bit arithmetic extends to 32 bits, executes existing checked arithmetic,
checks the original semantic range and reduces. This is one bounded helper call.
Bitwise operations and comparisons retain exact widths. Narrow ABI extensions are
explicit. Shared owner/static layout uses 1/2/4/8-byte widths. The existing aggregate
return scratch convention retains eight-byte slots with width-correct accesses.

Small recursive conversion helpers preserve the existing dispatch architecture;
iterative child discovery includes operands. Parser nesting 64, AST depth 128,
ordinary/required nodes 512/4096, per-required executed visits 4096 and cumulative
parsing/evaluation work 262144 remain unchanged, as do aggregate/static/access limits.
Conversion emission shares the 262144-instruction compilation budget with scope
entries, validation arms and cleanup preflight. Transfers are not charged twice;
substitution rules and exclusion of terminators from the instruction metric are
unchanged. Native expansion is bounded per instruction, not a universal memory,
object-size or execution-time bound. No stack-size, optimization, toolchain or
dependency change is introduced.

## Bitwise shifts and literal decoding (v0.20)

The lexer retains complete digit-led ASCII numeric candidates and validates them
with the shared checked u64 magnitude decoder. Lowercase radix prefixes and strict
separators are handled directly in one scan without a normalized allocation; after
magnitude overflow, lexical validation still examines the remaining candidate.
A well-spelled excessive magnitude retains semantic-phase range rejection; malformed
spelling is a lexical error.
Semantic checking, required evaluation and lowering reuse this decoder while tokens
and AST nodes retain source spelling. No source-size or digit-count policy is added.

Ordinary and required shift typing use small dedicated helpers. Established-type
discovery takes evidence only from the left. Count checking supplies no expected
type. Existing binary lowering saves the left value before evaluating the count,
including nested calls/control flow. Typed IR has ShiftLeft/ShiftRight binary variants
with intrinsically checked semantics; no separate guard token or unchecked variant
exists. Independent validation requires available integer operands and an exact
left-typed result, while allowing well-typed operations whose runtime count will fail.

Native lowering extends a count to I64 using its own signedness. An unsigned
comparison against the left width rejects negative sign-extended counts and all
oversized positive counts, including u64::MAX. Only after that check is the count
adapted to the left machine type. Cranelift ishl/sshr/ushr operate at the semantic
8/16/32/64-bit width; backend legalization may use wider physical registers without
changing that width. Existing layouts, loads/stores, owner coherence, reference
returns and argument conventions are unchanged. Required shifts use bounded i128/u64
operations after explicit count validation, with fixed-width signed interpretation.

All previous resource limits remain. Each shift uses existing AST/evaluation charges
and raw instruction emission charges, including validation-only arms; cleanup retains
its shared preflight reservation. Checked destination inspection sees shift instructions
under the existing per-function work budget. Native check/shift expansion has constant
size per instruction and adds no compiler IR budget category. Small helpers preserve
existing recursive-frame discipline; combined projection, call, indexing, grouping and
lexical fixtures exercise actual compiler executables without increasing stack sizes.

## Fieldless nominal enums (v0.21)

The existing nominal table now distinguishes products (`variants: None`) from
fieldless sums (`variants: Some`). The historical AST `Struct` and semantic
`StructType` names remain internal table names; `Type::Enum` and `Referent::Enum`
are distinct from struct and primitive types. Table positions identify declarations;
`VariantId { nominal, index }` identifies construction and required values. Contextual
parsing preserves value identifiers. Mixed prerequisite discovery resolves forward
nominal references, including skipped variant expressions, without putting variants
in the value namespace. Copy is explicit; materialization and trivial destruction
remain independently derived. Existing arrays/structs recurse over these capabilities.

`EnumObserve` captures a private `Type::EnumObservation(nominal)`. It selects an enum
from a whole/projected place, reference descriptor, checked indexed access, or fresh
SSA enum value. Place/reference inspection never uses an ordinary semantic Copy load
on a non-Copy owner. Fresh non-Copy operands are consumed once. Discarded enum call results are saved
and explicitly destroyed through the existing full-expression temporary path,
including when their trivial destruction emits no native call. The observation is
usable only as internal transport and exact-type equality/inequality input: signatures,
source locals, aggregates, static data and enum reconstruction reject it. Lowering
spills the left observation before evaluating the RHS, preserving ordering through
calls and control flow. Boxed source metadata avoids enlarging recursive dispatch.

Independent validation checks enum table shape/bounds, every variant constant,
observation source/result, block-local availability, ownership consumption and exact
comparison types, including structurally unreachable instructions. Authorization
adapts observation reads to the existing read effects for binding, loan and checked
index analysis; this adapter is not accepted as semantic non-Copy extraction IR.
Native addressing reuses those read paths only after validation. Receiver comparison
is permitted, while direct enum extraction and enum subobject/reference replacement
remain rejected. Possible origins, parent liveness and outgoing-reference cleanup
rules are unchanged.

Native enum/observation scalars use I32 privately. Shared layout gives enum leaves
four-byte size/alignment; aggregate flattening, coherent addressable storage, scratch
returns and pointer returns are retained. Flat static initializers carry exact enum
constants, independently validate them and encode target-endian tags. No evaluator
handle, host address, runtime enum metadata or integer-to-enum reconstruction is used.

### Enum resource accounting

Enums consume existing nominal/type-table slots (4096 combined aggregate entries).
New practical bounds are **4096 variants per enum** and **16384 variants per
compilation**, independent of use. The former bounds each linear name lookup and
matches the nominal-node scale; the latter bounds total variant metadata and
validation work at the existing written-edge scale. These are compiler limits, not
language semantics. Parsing checks before growing variant tables and uses checked
cumulative arithmetic. Semantic collection rechecks before copying declaration data;
independent IR graph validation checks nonempty/unique variants and both bounds
before capability/layout expansion. Whole-graph capability refresh charges variant
entries to the existing 262144 type-formation work budget before graph validation.
Lookup is bounded linear in the selected enum (at most 4096 names), not constant-time;
identifier bytes retain existing input-processing costs.

An enum value/observation counts as one scalar component/subobject. All existing
expression, graph, constant, materialization, layout, static-data and checked-destination
limits remain. Every emitted enum constant and observation uses the shared 262144
instruction budget; cleanup retains preflight reservation and prior substitution and
terminator treatment. Cached enum initializers cannot bypass declared-result or
physical static-data charges. No new unbounded recursive walk is introduced; existing
bounded layout, aggregate and expression traversal remains. These limits are not a
universal time, stack or memory bound.

### Parser stack regression preserved by executable tests

The first complete v0.21 debug run exposed a host stack overflow in the existing
60-level nested runtime-index fixture. A standalone phase harness failed during
parsing, before semantic checking or lowering. Adding the variant AST increased
pressure in the monolithic primary/projection parser frame. Primary construction
now returns from a separate helper before suffix/index and infix recursion begins,
so those construction locals no longer accumulate along nested index paths. Parser,
AST, projection and expression limits, compiler profiles and host stack size are
unchanged. Existing executable boundaries and the new enum-plus-deep-index/group
fixture exercise this correction; the evidence is finite, not a universal proof.

## Payload enums and basic matching (v0.22)

Variant declarations carry a fieldless/positional/named kind and exact component
types; constructions retain source-order operands with declaration-order destinations.
Mixed dependency formation includes every alternative, including zero-length edges.
Copy, destruction and materialization capabilities derive across all alternatives.
Value arena nodes contain only active children; flat static preorder validation
requires exactly those children with exact types and independently validates tags.

Lexical value uses now retain declaration spans until semantic local IDs are known.
This permits arm bindings to be established in declaration order without relying on
source-order numeric local allocation. Required matching uses scoped type-only
resolvers during checking and actual immutable values during selected evaluation.
No type-only placeholder is installed in the value arena. All arms contribute
conservative prerequisites. Required arm-local numeric contexts retain exact types
and check evaluated bounds/counts without runtime fallback.

`EnumConstruct` consumes complete typed payload operands. `EnumSelect` captures a
place/reference/indexed source or transferred value and produces a private selection
identity. It must be the final instruction before `EnumSwitch`. Every distinct
switch target has only this predecessor, enters a fresh arm scope, declares its
bindings, then performs one atomic `EnumBind` before any body operation. Validation
checks exact nominal/variant identity, source mode, complete consuming coverage,
Copy permission for inspection, declaration order, unique fresh destinations and
all edges, including unreachable predecessors. Selection identities cannot be
stored, called, returned, forged, reused or separated from immediate binding.
The fixed protocol is deliberately narrower than general dominance/refinement
analysis; it prevents stale evidence without adding runtime lifetime metadata.

Binding analysis initializes the selected destinations atomically. Existing loan
analysis authorizes selection through the established read adapter. Captured source
pointers remain valid through the constrained prelude; consuming captures own their
complete transferred backing. No payload references escape. Arm result spills live
in the enclosing scope and transfer before arm cleanup. Ordinary cleanup elaboration
and its shared instruction reservation are retained. The backend emits tag-dispatched
active-only recursive destruction instead of flattening mutually exclusive fields.

The shared layout uses a u32 tag and naturally aligned payload union. Payload enums
travel as opaque u32 storage words; construction zeroes full backing, and active
payload operations use typed child layouts only after selection. Nested products
and arrays contain these opaque components. Existing hidden scratch returns use an
eight-byte slot per transport component; reference returns remain native pointers.
Static objects encode only active typed children into zeroed full backing. Fieldless
enum representation and ABI remain unchanged.

### Payload and match resource accounting

Existing limits remain unchanged. Additional practical bounds are 16384 declared
payload fields per compilation, 16384 bindings per written pattern, 262144 cumulative
parsed pattern names, and 262144 runtime selection metadata units (variants, arms and
bindings) per compilation. Required
match metadata work is charged to cumulative required work. The type graph counts
all alternatives' subobjects (4096 per type, 65536 cumulatively); the 1024 component
bound counts the tag plus the largest active alternative. Zero-length edges still
participate in depth/cycle/capability validation. Maximum nesting remains 64.
The parser permits at most 4097 arms (4096 variants plus a final wildcard). Field
metadata uses the existing cumulative variant scale; work counters use the existing
262144-unit compiler budget scale. Parsed names count written field/binding names;
explicit named renaming writes two names. These are implementation bounds, not new
language restrictions on the eventual matching design.

Native payload transport has a 4096-component per-type and combined-signature cap.
This allows wider opaque storage than the 1024 logical active components while
bounding private argument/scratch expansion; existing shape limits can dominate it.
A separate 262144-unit preflight bounds enum-related transport, dispatch and cleanup
expansion over a compilation. It charges payload-containing place storage, result
transport, installs/replacements, selected bindings and switch edges; explicit
termination and every possible destructible payload-containing owner at scope exit
or root return reserve recursive subobjects plus alternative dispatch work. Vacant
or moved owners are conservatively reserved. Transferred cleanup instructions do
not charge again; other instructions retain their existing 262144 shared raw/cleanup
budget and terminators remain outside that instruction metric. Enum switch edges
have their own selection/expansion charge. Type preflight traversal is separately
bounded at 262144 visits/alternative entries. Checked counters precede native
transport buffers, captures, switch tables and destruction CFG expansion. Static
bytes, active initializer nodes, cached declared results and materializations retain
existing independent budgets. These limits do not bound all compiler time or memory.

The first v0.22 broad debug run caught a deep ordinary-call parser stack regression.
Primary dispatch, call parsing and heavyweight named construction/conversion parsing
now have separate frames; no nesting limit, host stack or build profile changed.
Existing 60-index/62-call fixtures and combined enum/default/match/call executables
exercise the correction. Layout/capability/lowering paths remain recursively bounded
by existing type/expression limits; finite tests are not a universal stack proof.

Established match-result types propagate into enclosing expressions, including
full-width integer comparisons. Inference caches selection plans so it does not
allocate bindings twice. A development regression initially defaulted these operands
to i32; ordinary and required full-width tests now retain the established arm type.

### Pending assignments across nested RHS scopes

Destination protection retains its establishment scope as well as the exact
owner/descriptor, borrowed mode and projected region. A match arm may exit while
an enclosing assignment remains pending: the protected owner and descriptor must
remain valid, and protection is neither cleared nor reestablished at that exit.
The existing occupancy and loan analyses still reject owner/descriptor invalidation,
retained-ancestor violations and overlapping exclusive operations. Checked indexed
writes retain their original bounds evidence, captured address and conservative
region; their access-plan validation is unchanged.

The ordinary may-alternative fixed point includes establishment scope. None still
means an unprotected incoming path. A matching write must have definite identical
region/mode/scope on every incoming path and occur in the establishment scope.
Exiting that scope, ending the full expression or returning with an outstanding
protection rejects. An owner/descriptor scope exit also rejects independently.
This permits child RHS cleanup before replacement while rejecting an inner
reservation that attempts to escape to an outer continuation. Completed loop
assignments discharge before fresh establishment; no cancellation or general
predicate correlation is introduced. Non-completing paths, including existing
zero-count validation sinks, do not invent an installation or cancellation.

Scope-qualified protection analysis has a separate 262144-unit per-function work
allowance using the existing checked-destination scale; the indexed-access allowance
and all existing limits are unchanged. It charges active alternative establishment during fixed-point propagation,
state copies, CFG propagation and scope/expression-boundary inspection before
copying or growing the corresponding metadata. Checked failed charges leave the
counter unchanged. Existing occupancy vectors and unprotected entries retain their
previous representation. The final validation walk also remains bounded by the
existing generated-instruction limit. This bounds added alternative-processing work, not
all CFG processing, compiler time or memory. The correction adds no recursive
traversal, IR operation, native metadata or change to the match selection protocol.

## Advanced matching and payload loans

`pattern_parser` retains the existing basic enum syntax/protocol where no
refinement is needed. Typed structural patterns in `patterns` carry exact types,
variants, component paths, access modes and inclusive integer intervals. Coverage
uses an iterative specialization matrix, splitting integer intervals at written
endpoints rather than enumerating integer domains. Guards never establish
guaranteed coverage. Runtime alternatives expand only under a checked work budget;
required matching instead uses bounded explicit backtracking. Both retain written
alternative order and skip to the next arm after a false guard.

Advanced runtime IR separates `MatchCapture`, `MatchProbe`, tentative `MatchBind`,
`MatchGuard` and committed `MatchBind`. Capture records either transferred ownership
or a stable authorized place/address. Probe tests enclosing tags before typed child
reads. Tentative scopes contain only eligible Copy values and shared descriptors;
their cleanup precedes guard dispatch. Committed binding atomically establishes
all selected owners/capabilities. Consuming wildcards become hidden owners, in the
same depth-first declaration order as explicit bindings. Existing reverse cleanup
therefore implements the accepted ignored-payload ordering. Outgoing expression
results enter parent-scope internal storage before arm cleanup.

`advanced_ir` checks exact patterns, complete bindings, permissions, all structural
predecessors (including unreachable ones), and finite capture/selection/guard/commit
state across every CFG edge. Unequal incoming evidence, reuse, abandonment and
invalid scope exits reject. An independently proven exhaustive unguarded pattern
set makes the explicit terminal `MatchFail` self-loop unreachable at runtime; it
does not fabricate a value or discharge ownership. Basic enum selection retains
its existing validator. Ordinary ownership, initialization, destination protection
and cleanup validation still run over both protocols.

Payload paths add exact nominal/variant/component steps to existing field/index
paths. Checked compact IDs preserve the existing 16-byte projection-step size and
64-step path bound. Siblings within one active variant may be disjoint; different
variants of one enum conservatively overlap despite distinct semantic identities.
An analysis-only expansion translates committed references to existing borrow and
reborrow effects. Synthetic loan IDs retain an arm boundary through copies, calls
and descendant lineage. Outer stores and returns reject even for static referents.
For each reachable pending capture, loan analysis snapshots the complete possible
storage origins and retained descriptor ancestry at the capture instruction after
its existing CFG origin fixed point. Structural tests, tentative bindings, guard
evaluation and false-guard continuation keep these dependencies until commitment
or the validated failure path. Whole-owner movement, destruction, replacement and
scope termination cannot invalidate any possible origin; descriptor invalidation
cannot end the immediate or retained ancestor capability. Projected regions still
use existing overlap checks, so unrelated guard effects and disjoint sibling
access remain available. The snapshot is conservative across CFG joins and loop
reentry, while committed payload references retain their separate arm-local loan
and lifetime obligations. Additional lineage visits, origin projection and
pending-dependency comparisons charge the existing pattern-work budget.

Native matching reuses the existing tagged layout, opaque owned transport and
pointer representation. Captured addresses execute once, including checked indices.
Probes short-circuit before inactive typed reads; payload references are exact
validated offsets into existing storage. No runtime loan metadata, partial owner
flags, new public ABI or payload layout is introduced.

### Pattern work and stack boundaries

All previous limits remain. New pattern depth is 64 (also subject to the existing
combined parser and expression limits); cumulative parsed pattern nodes are 262144.
The 262144-unit pattern-work scale separately bounds compilation-wide source pattern
checking/coverage/alternative expansion, required pattern evaluation, runtime
lowering, and independent IR metadata. It bounds each function's independent
evidence analysis, analysis-effect expansion and new payload-region checks.
Units include visited nodes, child slots, specialized matrix cells/rows, interval
cuts, copied continuations, alternative products, binding-path steps, remapped
semantic records, capture states, CFG propagation and compared region pairs.
Checked charges precede the corresponding expansion; failed individual charges
leave their counter unchanged. Counters do not reset per written arm or alternative.
Independent metadata counts every candidate and binding path, including unreachable
ones. New instructions also use the unchanged compilation-wide raw/cleanup budget;
hidden owners retain existing cleanup preflight. Terminator treatment is unchanged.

Pattern depth, ordinary expression size, type shapes and instruction budgets may
dominate individual pattern limits. Runtime alternatives intentionally trade bounded
body duplication for explicit candidate evidence; large products can be rejected
even when symbolic coverage is inexpensive. Analysis normalizations are bounded
compiler data, not emitted program instructions. These allowances do not bound all
compiler memory or execution time.

Recursive expression dispatch keeps large emission frames in separate helpers.
The implementation caught and corrected both projection-size growth and a heavy
advanced-match lowering frame against real debug compiler processes. Patterns,
type/layout and existing expression paths retain bounded recursion; coverage,
required backtracking, native probe traversal and evidence processing are iterative.
Deep normal matches avoid copying whole semantic records; alternative-body remaps
are precharged. No host stack, build profile or existing nesting limit was changed.
