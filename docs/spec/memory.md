# Memory, ownership and access

Accepted semantics consolidated from MEM-001–010, TYPE-011.53–67/.73–96 and the relevant AR-09 refinements. [Execution](execution.md) owns destruction order and expression cleanup; [representation](representation.md) owns physical encodings and capability evidence.

## Static safety and runtime state

Safe ownership, borrowing and provenance guarantees must not inherently require runtime loan tables, storage identity registries, value generation counters or dynamic borrow checking. Static verification may be conservative, but source legality and safety cannot depend on optimization settings. Necessary runtime checks for dynamic bounds, external validity and allocation are different from dynamic ownership verification.

Compiler analyses, interpreters, verification tooling, sanitizers/diagnostic instrumentation and specific target representation mechanisms may use identity or provenance machinery. Actual representation metadata—such as slice lengths, dispatch information, allocator state or target-provided pointer properties—is not automatically a dynamic borrow checker. This clarifies TYPE-011.59's allowance for compiler-, runtime-, target-based or combined provenance realization: it does not impose runtime checking as the foundation of safe native Cernic.

The laboratory's universes, places, occupation/construction IDs and trusted transition assumptions are experimental machinery, not mandatory native runtime structures. [Conditional cleanup state](execution.md#conditional-initialization-and-cleanup), including drop flags where needed, is permitted and is not runtime borrow checking. Cernic does not promise the absence of all compiler-generated runtime state.

## Ownership, Copy and movement

Single ownership and automatic deterministic cleanup are the default, without mandatory tracing collection or manual free in ordinary safe code. Bindings and ordinary contents are immutable by default; ownership and permission to mutate are independent. Immutable owners may move. Access conventions distinguish ordinary read-only use, explicit exclusive mutation and explicit ownership-taking use consistently across methods, collections and generics. Method/function borrow contracts follow declared permissions, not inferred implementation details.

Existing non-Copy owned values transfer explicitly. Copy values copy implicitly; Clone is explicit. New owned temporaries and owned returns transfer without redundant move notation. Moves are also allowed for Copy values and invalidate the source path until valid reinitialization. Moving a borrowed descriptor transfers its dependencies, not ownership of its referent. Ordinary move-out from borrowed storage is prohibited; sound initialized exchange is permitted.

Fundamental inhabited ordinary primitives are Copy; Never's treatment remains unresolved. Tuples/arrays and eligible anonymous closure environments derive Copy structurally. Named types opt in explicitly, with compiler verification and conditional generic bounds; an enum requires eligibility of every variant, not just its active payload. Copy cannot allocate, fail, call custom duplication logic, duplicate cleanup responsibility or exclusive permission. Size does not change eligibility; expensive-copy warnings may be useful. Owning strings, lists, buffers and shared owning handles are not implicitly Copy. Resource ownership and incompatible/custom destruction prevent Copy. Eligible read-only descriptors copy with their dependencies; exclusive descriptors move or reborrow.

Clone creates a separately usable valid value without invalidating the original. It may run user logic, allocate or fail under its declared policy, and may deliberately share resources. It is not universally a deep independent copy. Conventional container clones duplicate owned storage; element independence follows element contracts. Direct sharing and external-resource duplication have separate operations. Unconstrained generics assume neither Copy nor Clone. [Errors](errors.md) owns panic/fallible duplication behavior.

Ordinary semantic relocation transfers initialized ownership into authorized suitable storage without duplication. The source loses initialized ownership even if residual bytes remain. The relocation itself is non-failing and invokes no user move constructor, clone, allocation or destruction of the transferred resource; preparation may fail. Physical lowering must preserve provenance, representation and observable execution—it is not permission for unrestricted memcpy. Address-sensitive restrictions survive generics, erasure and foreign wrappers. Ordinary generic parameters retain their movement guarantees; future immovable categories must not silently invalidate them. Detailed physical relocation remains open.

## Places, loans and dependency flow

Access operates on semantic places and projections. Structural paths, storage provenance and regions establish overlap; equal addresses do not establish equal places. A parent overlaps its descendants. Disjoint inline fields and straightforward constant indices may be recognized; indirect paths require provenance. Unknown overlap is rejected conservatively. Whole-receiver access contracts remain the default. Non-lexical lifetimes and field-sensitive borrowing, including nested independent fields, are long-term requirements implemented with progressively more precise analysis; general symbolic range reasoning is optional.

Independent overlapping read loans may coexist. Exclusive loans conflict with independent overlapping reads and writes. Either live loan prevents moves, destruction or other invalidation of the relevant storage. Borrowing requires valid initialized storage and an authorized path granting the requested permission. No loan outlives its resource or permission-bearing guard. Ending a borrow does not destroy an owner.

Copy, move, return and composition preserve origins and loan provenance. Derived loans cannot exceed parent permission, region or validity; conflicting parent access stays restricted until the child ends. Compatible parent reads during a delegated read may be allowed where sound. Invocation-exclusive access may transition to a returned read loan only when no conflicting exclusive permission remains accessible and provenance justifies it; conservative restrictions are acceptable. [Reservations](execution.md#assignment-and-reservations) define timing rather than weakening these rules.

Outer and inner permissions compose: read-only access to a mutable-reference descriptor cannot mutate its referent; exclusive access to a read-reference descriptor may replace the descriptor but not mutate the referent. Compiler-understood field/element/method projections and explicit dereference identify places rather than implicit movement. User-defined dereference hooks remain deferred.

Distinguish a borrow of descriptor storage from dependencies already carried by its value. A derived read view may avoid unnecessary dependence on descriptor storage but cannot erase the referent's loan. Dependencies may originate in argument places, carried arguments, environment places or captured external storage, including multiple origins and copied descriptors. Independent scalar results need not retain source loans.

Optional/Result and generic payloads carry dependencies uniformly. Initially track possible origins; verified active-variant selection can refine them. Consuming decomposition accounts for extracted, retained and ignored values and cleanup. Discharge only nonexistent or fully discharged dependencies, preserving copies, escapes, parents and other live values. Joins conservatively retain possible incoming origins. Clearing a payload can end its loan only when no dependent use remains. Arbitrary predicate refinement is deferred.

Before completion, replacement, destruction or invalidation, check outgoing success/error/control values and persistent captures against the resulting validity. Independence is relative to the storage or permissions being invalidated, not a demand that every result have a static lifetime. Owning a descriptor does not extend its referent's lifetime. Quantified invocation contracts must hold for every permitted lifetime. Modular contracts must expose enough origins; exact notation remains open.

## Lifetime contracts and stability

Borrowed values are first-class. Static type contracts carry abstract lifetime parameters/constraints alongside local origins and loans. Ordinary scoped parameters/local expressions infer relationships; independent inputs have independent lifetimes by default. Unambiguous single-source returns may elide a relationship; ambiguous public contracts must declare it rather than infer it from arbitrary bodies. Named types directly introducing borrowed relationships initially declare lifetime parameters, with use-site inference/elision.

Read references/slices are covariant in access lifetime and eligible referent; exclusive references/slices are covariant in their own access lifetime but invariant in referent. Compound variance is compiler-verified from usage, storage, aliasing and replacement; conservative invariance is acceptable. Unchecked variance promises are not. Borrowed generic payloads, separate compilation, variance and public lifetime changes retain these constraints; type-level identity is specified in [types](types.md#static-types-and-semantic-identity).

Distinguish validity for a region, absence of external borrowed dependencies and absence of non-static borrowed dependencies. Owned String need not live forever; static Text still depends on external static bytes. Static lifetime is not thread safety. Initially shared payloads have no non-static borrowed dependencies, transitively; more general borrowed sharing is deferred.

Address stability alone does not prove ownership, lifetime, permission or representation validity. Initially prohibit moving an owner while relevant dependent loans live, even when its backing allocation would stay put. Conflicting replacement, destruction, reallocation, removal and reset are also prohibited. Collection element loans depend on element storage; capacity does not authorize conflicting mutation. Heap allocation and field destruction order do not establish safe self-reference. Prefer offsets/on-demand views, external ownership or explicit sharing; pinning, stable-owner transfer and general self-reference remain deferred.

Checked splitting validates bounds, including empty endpoints, then delegates disjoint permissions. Consuming failure may explicitly return the original descriptor. Fresh disjoint arena allocation may preserve loans through a sound trusted contract; reset requires all dependent use and cleanup obligations to have ended. Interior mutability does not itself provide synchronization. Guard authorization must remain valid through dependent access and cleanup.

## Provenance and low-level access

Safe references and raw pointers have different contracts. Provenance relates a pointer to a storage instance and derivation; address equality/reuse does not establish that relationship or revive expired storage. Derivation preserves provenance and restrictions, without widening bounds, permission or lifetime. Checked pointer arithmetic needs valid storage/logical bounds and provenance in addition to numerical success. Ending positions may be representable but inaccessible as elements; element distance requires compatible established sequence relationships. Logical position is distinct from byte offset, including zero-sized elements.

Memory access requires applicable representation, provenance, storage lifetime, bounds, alignment, initialization, typed validity and authorization. A valid pointer encoding or non-null address alone supplies none of the missing obligations. Explicit unaligned operations do not establish ordinary aligned references or waive other requirements. Raw-to-reference/slice creation, splitting, interior mutability and external-storage relationships require explicit trusted obligations when not otherwise verifiable.

Pointer-to-integer conversion may extract an address. Integer-to-pointer conversion and numerical round trips do not independently establish or universally preserve provenance/access. External addresses need actual trusted storage, aliasing, lifetime and release contracts. Volatile/hardware behavior remains separate. [Representation](representation.md#pointer-representations) owns physical pointer metadata, null encodings and niche restrictions; function invocation requires its own callable/ABI contract.

## Implemented static borrowing subset

Version 0.7 implements whole-place shared and exclusive loans for primitives and primitive-field nominal structs, including borrowed parameters and explicit reborrows. A shared loan permits independent reads; an exclusive loan rejects independent reads as well as writes. Either live loan prohibits origin movement, replacement, destruction and storage invalidation. Creating a borrow must be legal even if its result is unused. Reference movement transfers capability and dependencies, never referent ownership or cleanup obligations.

Loan activity follows CFG reference-value liveness, including copies, moves, reference reassignment, pending call arguments, internal temporaries and descendants. A binding may remain in lexical scope after its loan's final use. Reassignment kills the former reference value; copies and live descendants retain their dependencies. Branches conservatively combine possible origins; loops reach finite fixed points. A scope exit or value invalidation is rejected if a later reference use needs that origin. Reexecuting a declaration or borrow instruction, or reusing its physical address, cannot revive an expired dynamic instance.

A callee may assume incoming reference validity and declared permissions. Callers enforce compatibility throughout left-to-right argument evaluation and the call: shared arguments may overlap, while exclusive arguments must be disjoint from every conflicting argument. References may escape through the explicit borrowed-return contract below, but cannot be stored in aggregates. The internal calling convention does not authorize arbitrary foreign pointers.

Derived shared access permits compatible parent reads but prohibits parent writes while needed; an exclusive descendant prohibits conflicting parent reads and writes. All live descendants retain their ancestors, including exclusive ancestors of shared children. Parent capability becomes usable after descendants' last uses. The analysis conservatively rejects moving, reassigning, dropping or ordinarily ending the scope of a parent descriptor while a descendant remains live, and rejects cyclic derivation relationships. The explicitly validated outgoing-return exception below separates callee descriptor termination from caller-owned capability validity. These are implementation restrictions, not permanent requirements to tie every derived view to descriptor storage.

The analysis does not correlate predicates or separate multiple dynamic executions of one static derivation beyond lifetime invalidation checks. Possible-origin and parent sets can therefore reject safe path-correlated programs. General reservations, multiple return origins, partial ownership and reference-containing aggregates remain future work. No runtime loan tables, generation counters, alias tests or lifetime checks implement these guarantees.

## Explicit borrowed-return contracts

Version 0.8 implements concrete reference results derived from exactly one explicitly declared borrowed input. The provisional `from parameter` syntax is mandatory even for a single input; this implementation does not yet provide the broader single-source elision permitted by the lifetime contract. All function signatures resolve before bodies, so forward calls and recursion use the same modular contract.

An unprojected result must reference the identical supported primitive or nominal struct type. Version 0.10 permits a resolved nested path through a borrowed nominal input; the result referent must exactly match its final primitive or nominal type. Shared inputs permit only shared results; exclusive inputs permit exclusive results or explicitly derived shared results. The declaration never performs attenuation by itself. Returning an existing shared descriptor copies its access and dependencies; returning an existing exclusive descriptor transfers them using `move`. Explicit reborrows may be returned, including nested reborrows and descriptors in nested local scopes. Referent ownership and destruction obligations remain with their owner.

Every reachable return must have nonempty provenance consisting exclusively of the declared input. Copies, moves, reassignment, internal places, branches, loops and borrowed call results preserve this obligation. Another input, a local owner, a mixed origin set or an invalidated capability cannot satisfy it, even if some caller supplies aliased arguments. Non-completing control flow needs no invented result. Structural/type checking still covers unreachable source and raw IR blocks; reachable CFG analysis establishes provenance.

The outgoing reference remains live during normal-exit cleanup. Only an already evaluated, provenance-validated return operand may outlive callee-local parent descriptors at return scope exits. Other live descendants still restrict descriptor termination. Ordinary movement, reassignment and scope exit do not gain an escaping-reference exemption. Owned storage remains protected throughout cleanup, and unrelated owners are destroyed in the established order. Panic during cleanup aborts without delivering the result.

At a call, arguments evaluate in written order and pending borrowed arguments remain live. The result inherits the declared argument's caller-side origin and applicable ancestors; other arguments' temporary loans may end when the call completes. Existing independent dependencies still apply. A moved exclusive input descriptor remains moved-from. Return contracts neither restore it nor make a fresh independent loan. The caller needs no callee-body expansion: every callee is separately validated against its signature. Shared and exclusive forwarding, recursion and mutual recursion are supported.

Returned-reference liveness includes copies, moves, reassignment, descendants, pending arguments, branches and loop back edges. Final use can restore owner or parent access before lexical scope end. Live exclusive descendants suspend conflicting parent access; shared descendants retain exclusive ancestor restrictions. Movement, destruction, replacement and destination protection remain enforced. Repeated calls cannot renew invalidated dynamic storage merely by reusing an instruction or physical address.

The implementation retains possible-origin unions, conservative parent-descriptor restrictions outside validated returns and rejection of cyclic derivations. It does not correlate predicates, infer lifetime unions, support reference-containing fields or partial ownership, or establish general memory soundness. [Compiler notes](../architecture/compiler.md#borrowed-return-representation-and-authorization-review) explain call-result identity and the renewed authorization review. Native pointer returns carry no lifetime metadata and are not a public ABI promise.

## Initialization and storage

Storage acquisition and typed suitability do not construct a value. A complete value exists only after applicable construction requirements and commitment. Numerical writes, zeroing, recognized tags, an absence encoding and historical observations do not independently establish initialization or authorize transitions. Initialized absence, partial construction, recoverable failure and an initialized error alternative are different states.

Track successfully established semantic fields/elements and active-variant obligations independently of physical offsets. Compact sequence tracking is permitted if it preserves logical distinctions. Zero extent does not imply initialization or erase distinct logical obligations. Incomplete parents are not complete valid values and do not acquire ordinary complete-parent destructor obligations. Storage release must account for outstanding live responsibilities.

Storage and value lifetimes are independent. Reinitialization never revives old value relationships or old access authorization. Current state, transition history and semantic location are distinct; persistent place identity cannot preserve expired enclosing construction/value authority. Copy/move/return and permitted partial transfer update applicable states; unchanged components remain initialized, but initialization tracking alone does not authorize a transfer. Rejected validation and recoverable failure after construction began are distinct, with operation-specific commitment/cleanup rather than universal rollback. [Execution](execution.md) specifies cleanup and replacement behavior.

### Implemented binding instances

An immutable binding may initialize at most once per dynamic binding instance. Its initialization history remains set after a move or explicit destruction, independently of current value existence. Mutable bindings may reinitialize after either operation. In the primitive and finite nested struct subset, mutable assignment is permitted when reachable incoming paths disagree about initialization; an occupied recursively destructible value is destroyed before replacement, and an absent value is not destroyed. Initialization completes only after the RHS completes. A fresh lexical scope instance resets declaration activity and history; it does not revive a prior instance's value. These safety facts are established statically, without runtime ownership checks or registries. Compiler-generated cleanup flags may retain path-dependent destruction obligations as specified in [execution](execution.md#conditional-initialization-and-cleanup); residual storage bytes never restore ownership.

## Shared ownership and allocation

Shared ownership is explicit reference-counted ownership, primarily through library abstractions with trusted support. Ordinary owners have no mandatory counting cost. Additional strong ownership is explicit; moves do not increment ownership. Distinct non-atomic local and synchronized/atomic thread-safe sharing are intended. Thread-safe bookkeeping does not establish thread-safe data access or destruction; transfer, sharing and affinity constraints remain separate.

Strong cycles are permitted and may leak; no required cycle collector or general static prevention. Weak handles do not keep values alive and require checked strong acquisition before access, synchronized with final release when concurrent. They cannot resurrect destroyed values but may retain storage/metadata. Final strong release destroys the value under applicable cleanup conditions; scheduling can affect timing/thread. Safe code does not promise universal leak freedom. Avoid hidden owner creation or general safe abandonment without a justified use case.

Shared mutation requires verified exclusivity or explicit synchronization. A count of one is insufficient when aliases or concurrent weak upgrades conflict. Controlled interior mutability, mutexes and checked unique access are intended; automatic copy-on-write is not the default, explicit COW optional, general runtime-checked cells deferred.

Use a general-purpose default allocator backed initially by a platform-compatible implementation. Specialized allocators are explicit library choices. Application-wide default selection at build time or controlled startup is intended; avoid arbitrary switching or libraries replacing the application default. Allocation-free programming is an architectural requirement; freestanding support and allocation-effect proofs remain future work. Ordinary/fallible failure policies are in [errors](errors.md#failure-guarantees-and-completion).

Owners retain or recover compatible deallocation information: allocator provenance, size/alignment and required allocator/backing-storage lifetimes. Allocator state may be specialized, stored, borrowed, shared or owned where safe, without unnecessary default per-object overhead. It must remain valid through dependent cleanup. Moves preserve that information without silent migration. Cloning generally preserves strategy where documented/supported; explicit clone-into-another-allocator is intended and not every type must provide ordinary Clone.

Arenas, pools and fixed-buffer allocators are intended. Value destruction, individual deallocation and bulk reclamation are separate. Storage-only arenas are foundational: ordinary owners clean values while storage may remain reserved. Trivially destructible bulk arenas still respect live access; trivial destruction is not Copy. Short-lived regions conservatively restrict sharing and must account for strong owners, weak metadata and allocator dependencies. Destructor-tracking arenas are optional/deferred. Allocators must satisfy requested size/alignment or fail, avoid improper overlap of independent live allocations, preserve contracted lifetimes and use compatible release mechanisms. Raw implementations require appropriate trusted boundaries.

## Field-sensitive borrowing

Version 0.10 represents a region as a semantic root and a resolved projection path. An empty path denotes the whole root. For the same root, containment means path-prefix inclusion, and overlap means either path contains the other. Distinct roots and divergent sibling paths do not overlap. Paths may end at intermediate aggregates or primitive leaves. Overlap does not grant authorization: every derived access must remain contained in its parent capability. Symbolic incoming parameters retain the caller-established aliasing contract; distinct shared parameters may physically alias.

`&owner.field` and `&mut owner.field` borrow initialized whole storage. Exclusive direct access requires a mutable owner. `owner.field = rhs` mutates an initialized mutable object and follows existing assignment compatibility. It cannot initialize a partial object. Moves, replacement, destruction and scope invalidation remain whole-object operations and conflict with every live field loan. Temporaries, restricted destructor receivers, partial moves and references stored in structs remain unsupported.

`&parent.field` and `&mut parent.field` derive access from a struct reference, as do explicit `&(*parent).field` forms. Shared parents cannot grant exclusive access. Projection through a reference appends a relative suffix to its actual region. A subsequent `&mut *field_reference` retains the same region; it cannot recover whole-object or sibling authority. The reference binding's mutability is independent of its carried capability.

A parent can access a sibling disjoint from its live child, subject to other active restrictions. Shared descendants permit compatible overlapping parent reads; exclusive descendants prohibit overlapping parent access. Every ancestor retains its original region and capability. Thus a whole-object exclusive ancestor continues restricting direct owner access even if its last live child is a shared field reference. Direct `&mut owner.x` need not impose the same restrictions as borrowing the whole owner and projecting x. No automatic ancestor narrowing occurs. Descriptor movement, destruction and reassignment remain conservative whole-descriptor operations.

Field loans end independently at their final uses. Copies, moves, pending call arguments and descendants retain dependencies. Disjoint exclusive arguments, including siblings from one parent, are supported; overlapping arguments and conflicting later argument evaluation are rejected. Joins preserve all possible regions and parents without predicate correlation; repeated static instruction IDs do not renew old dynamic capabilities.

A contract such as `fn x(p: &mut Point) -> &mut i32 from p.x` declares the exact immediate returned region. Every possible return must derive from that field of that input, not its sibling, an owned parameter, local storage or a different possible origin. An unprojected contract continues requiring the entire declared referent. Forwarding and recursion compose explicit contracts; primitive identity helpers preserve the caller's existing field region. Projected calls create derived result loans even when both input and result are exclusive, retaining the actual argument's full ancestry. Unprojected equal-capability calls preserve their existing identity-transfer behavior. Non-origin arguments do not become result dependencies.

Unit fields have distinct semantic identities even when native addresses coincide. They participate in overlap, containment, loans, protection and return validation like other fields, without per-field payloads or destruction state. Native address lowering is an internal implementation choice, not a stable reference or aggregate ABI. These guarantees cover the implemented subset; general splitting/recombination, partial ownership and general lifetime solving remain deferred.

## Implemented array ownership and indexed regions

Version 0.12 implements the structural Copy contract for supported arrays and explicitly opted-in nominal structs. Existing non-Copy arrays require explicit movement; eligible arrays copy through authorized reads. Fresh construction/call results transfer directly. A complete array owns all actual contained instances; zero length means no element instances, not absent complete-owner initialization or type identity.

Regions now use typed Field and Index steps. Equal roots overlap exactly when either complete path is a prefix of the other; distinct indices diverge even for zero-payload elements with coincident addresses. Derived paths append to actual parent regions. Empty projections preserve the region, and ancestors retain their original extent/capability. Calls, exact returned provenance, joins, repeated instructions, descriptor stability and outgoing scope-exit restrictions follow the existing hierarchical rules. These constant indices are statically checked. The v0.18 runtime-index subset below adds dynamic bounds checks, without runtime borrow metadata.

Constant-indexed primitive assignment protects the exact typed path. Disjoint element access may proceed during the RHS; overlapping exclusive access and whole-owner/descriptor invalidation remain restricted. Definite matching protection, including absence alternatives at joins, is required before discharge. No partial ownership or per-element initialization state is introduced. The limited `.len` expression has no referent access or loan-liveness effect; descriptor-state and grammar requirements are specified in [syntax](syntax.md#fixed-size-array-subset-v011).


## Implemented Copy capabilities

Version 0.12 derives `Copy([T; N])` from `Copy(T)` regardless of N. In particular `[Resource; 0]` remains non-Copy when Resource is non-Copy, although it contains no elements and requires no destruction. Primitives/unit and shared references remain Copy; exclusive references remain non-Copy regardless of referent capability. Ordinary nominal structs remain non-Copy by default. Provisional `copy struct` opt-in requires every field to be Copy and forbids custom or inherited destruction obligations. Forward and unused declarations receive the same validation. For this subset Copy implies no destruction obligation; the converse does not hold. Capability derivation is independent of layout, size, byte readability and ABI.

An authorized initialized whole value, contained Copy aggregate or Copy referent may be read into an independent owned value. This leaves the source initialized and captures its current payload at evaluation time. Copies of shared reference descriptors retain their dependencies; owned copied aggregates contain no references and retain no source loan. Reference-based copying keeps the capability live through the read. Complete semantic regions, including zero-payload regions, remain subject to overlap, containment and ancestor restrictions. Copy does not grant access or allow a parent to read through a conflicting descendant.

Explicit movement and destruction of Copy bindings still vacate them and preserve immutable initialization history. Partial moves, partial destruction, aggregate-subobject replacement and movement out of references remain unsupported. Whole-object self-copy assignment is permitted when authorized; self-move remains rejected. Restricted destructor receivers still support only primitive inspection; aggregate receiver copying is deferred. Named array length queries retain their v0.11 type-only boundary and differ from initialized Copy reads.

Tuple and closure Copy, generic conditional capability bounds and automatic expensive-copy warnings remain unimplemented. No size threshold changes Copy eligibility, and no user-defined Copy method or bytewise-copy guarantee is introduced.

## Immutable static origins

Version 0.17 adds explicit persistent immutable storage roots. A shared borrow of a
static or its supported projected subobject retains exact declaration and semantic
path identity. Persistent storage is neither a scoped owner nor a constant materialization.
A local descriptor ending does not invalidate it; no static ownership, replacement,
occupancy flag or shutdown cleanup is introduced.

Resolved return contracts distinguish borrowed parameters from static declarations.
A static contract authorizes only the exact named static/path, with shared access and
identical referent type. Copies, moves, reassignment, branches, loops, reborrows and
calls preserve possible origins. Borrowed-input calls propagate actual static origins;
static-origin calls acquire no invented input dependency. Different statics and sibling
paths never satisfy each other's exact contracts, including zero-sized subobjects.

Persistent roots do not bypass descriptor state or retained-parent restrictions.
An ordinary parent descriptor still cannot end while a retained descendant needs it,
except for the existing already-validated outgoing-reference treatment. Possible local
or incoming-parameter origins remain distinct and must satisfy their own lifetime and
return obligations. Cleanup of unrelated owners, outgoing-reference liveness and
abort-only failure retain the established rules. Static lifetime is not thread safety.

Direct static extraction and mutation are unsupported. Reads through valid shared
references use existing Copy authorization; static origin grants no additional Copy,
exclusive permission, region, pointer arithmetic or broader temporary lifetime.

## Implemented runtime-index authorization

Runtime indexing extracts only Copy selected values by value and writes only the established primitive
subobject subset. A dynamic access conservatively authorizes the region before its first
runtime index. Known nominal fields and constant-index prefixes retain disjointness; suffix
precision after a runtime index is deferred. Distinct runtime expressions are never assumed
disjoint. All possible reference origins and retained ancestors remain subject to the existing
loan rules. No persistent dynamic reference or source-visible checked pointer is introduced.

During index evaluation, the compiler retains numeric selections and forbids movement,
destruction, whole replacement, descriptor retargeting and scope termination of the root.
It captures no address until selection completes. Subsequent RHS protection uses the conservative
region and retains the exact native destination until one matching write. Compatible reads
remain allowed; conflicting access and invalidation remain rejected. These are implementation
boundaries, not changes to the structural Copy or general reservation contracts.

## Implemented enum inspection

Fieldless enum owners follow existing initialization, movement, whole replacement,
explicit destruction and scope rules. Named enums require explicit Copy opt-in;
arrays derive Copy from the element even at length zero. Trivial representation or
absence of destruction does not grant Copy. Explicit move/drop vacates Copy bindings
too. Enum-containing aggregates retain other components' destruction obligations.

Equality/inequality may observe an initialized enum owner, selected enum subobject,
or authorized enum reference without extracting an owned value. This read requires
ordinary loan, descriptor-state, destination-protection and retained-parent authority.
Checked runtime-index inspection retains the existing conservative array region and
bounds checks; it is an exception to Copy-only *value extraction*, not an additional
ownership operation. Destructor receivers may inspect enum fields for comparison,
but cannot extract even a Copy enum value through this restricted receiver capability.

The observation is a private comparison snapshot, not an enum owner or a loan that
extends the source lifetime. Ordinary reads through references/projections still
require Copy. Shared/exclusive enum borrowing, projected reborrows, exact return
contracts and shared static origins reuse existing authorization. Whole local enum
replacement is supported; replacement of enum subobjects or through references,
persistent runtime-indexed borrowing and partial ownership remain deferred.

## Implemented payload matching and cleanup (v0.22)

Payload enum Copy eligibility requires explicit nominal opt-in and Copy eligibility
of every alternative. Materialization is independently type-wide and excludes
custom destruction transitively, even through zero-length arrays. No active variant
can weaken those requirements. The authoritative structural Copy contract above is
unchanged. Whole enum owners use ordinary initialization, movement, borrowing,
replacement and cleanup; subobject/reference replacement remains deferred.

Basic by-value read-only matching requires an initialized source and existing loan/descriptor
permission at capture. It copies every selected Copy binding before entering the
arm body, retaining no payload reference or source loan afterward. Explicit `ref`
patterns in the extension below instead retain arm-scoped capabilities. Non-Copy payloads
may be ignored but not extracted. Consuming matching transfers the complete value
once and initializes every immediate payload binding in declaration order, including
named patterns written in a different order. The former enum has no remaining
cleanup obligation. Each binding is then an ordinary arm owner; moves, nested scopes,
return/break/continue and reverse declaration-order cleanup apply normally.

Unconsumed enum destruction dispatches only on its active variant and recursively
destroys payload components in reverse declaration order. No inactive field is read
as a typed value. Panic remains abort-only. No per-payload occupancy or partial-owner
state is introduced. The v0.23 extension below adds arm-scoped payload references
and specifies ignored-owner cleanup without introducing partial ownership.

## Arm-scoped payload capabilities (v0.23)

A payload reference identifies its storage root and exact nominal, variant,
component, field and fixed-index path. Distinct components remain semantically
distinct even when zero-sized offsets coincide. Different variants conservatively
overlap. Payload access requires independently validated active-pattern evidence;
ordinary field/index IR cannot fabricate it.

Shared and exclusive bindings use existing reference representations and loan
rules, including retained parent descriptors. Exclusivity requires an authorized
mutable owner or exclusive reference and begins after successful guard cleanup.
Copying, moving, reborrowing and borrowed-input forwarding retain the arm boundary.
A payload capability cannot be assigned outside that boundary, returned from the
function, stored in an aggregate or produced as a match result. Shared static-root
payload borrows retain the same boundary; persistent storage is no escape exemption.

Pending captures protect the actual owner/descriptor and selected region through
guard evaluation. Unrelated effects remain permitted; invalidation, retargeting and
overlapping exclusive operations reject. Runtime-indexed captures retain their
original checked address and conservative containing-array region. Persistent
runtime-indexed payload references remain deferred. Primitive runtime indexing
through a valid payload array reference uses existing checked access rules.
Primitive payload writes are supported; whole payload/variant replacement, movement
or destruction through payload references remains deferred.
