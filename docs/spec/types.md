# Types and values

Accepted semantics consolidated from TYPE-001/002/005/006/007/010, with their accepted refinements. [Compatibility](compatibility.md) owns inference and adaptation; [representation](representation.md) owns physical layouts and independent capability evidence. Neither document defines the grammar.

## Static types and semantic identity

Every expression and binding has a statically established type. Mutation does not change a binding's type. Unsafe code remains typed and obeys ordinary ownership rules; particular unsafe operations carry explicit obligations. Dynamic typing is not part of the initial language. Tagged values and explicitly erased interfaces provide controlled runtime variability.

Identity, compatibility, convertibility, representation equivalence and capability satisfaction are different relationships. Identical types alone do not authorize an operation. Common behavior, matching field layouts or common interface satisfaction do not make concrete types identical or invent a common erased type.

Named structs, enums, interfaces and opaque declarations have nominal identity. Tuples use ordered element types and arity; fixed arrays use element identity and established length. Transparent aliases preserve identity and cannot establish independent interface behavior. A single-field nominal wrapper creates a distinct type; it uses explicit applicable operations to convert to or from its field type. Composition, functions, generics and interfaces replace class inheritance.

Generic identity includes the originating declaration and normalized applicable type, typed constant and lifetime arguments. Equivalent evaluated constants with the same established parameter type, and aliases to the same type, do not create distinct instantiations. Lifetime relationships remain significant during semantic comparison; equivalent binder renaming preserves identity, while approved lifetime shortening is adaptation. A lifetime parameter does not create a new nominal declaration. Erasing lifetimes from machine representation must preserve verified contracts.

Function items identify their declaration and instantiation; anonymous closures their expression and instantiation. Function pointers use the complete semantic signature, including ordered types, parameter access, results and dependencies, lifetime binders/constraints, safety, ABI and applicable variadic contract. Parameter names do not matter. Independent opaque declarations remain distinct even if their hidden types coincide; erased abstraction identity reflects exposed interface, access, dependency and storage contracts. See [abstraction](abstraction.md) for invocation and implementation selection.

Imports, renaming and re-exports preserve originating identity; independent declarations do not. `usize` and `u64` remain distinct even on a target with equal widths. Semantic identity does not imply source-version, ABI, metadata or persistent-format compatibility. Stable package identity remains [open](../open-questions.md). Bounded normalization, predictable comparison and useful diagnostics are requirements; interning and local compiler IDs are implementation choices, not persistent public identity.

## Primitive arithmetic

Initial integers are `i8/i16/i32/i64`, `u8/u16/u32/u64`, and platform-sized `isize/usize`. There are no ambiguous `int/uint` aliases initially; a byte uses `u8`. `i128/u128` remain intended, not an initial gate.

Ordinary integer arithmetic checks overflow/underflow, including negation, absolute value and minimum signed value divided by −1. Division truncates toward zero; remainder follows the quotient identity. Division and remainder by zero fail. Explicit fallible checked, wrapping, saturating and overflow-reporting operations are supported where meaningful; Euclidean operations are intended. Runtime failure follows [errors](errors.md); required constant failure is a diagnostic. Safe arithmetic has no undefined overflow behavior.

For signed integers, minimum value remainder −1 is zero: the remainder is representable even though the corresponding division quotient is not. Minimum value divided by −1 still fails; remainder by zero still fails. Backends must preserve this distinction explicitly.

Bitwise operations retain fixed width. Shift counts must be nonnegative and below the left operand width; invalid counts fail. Unsigned right shift zero-fills, signed right shift sign-extends, and left shift discards bits beyond the width. Explicit checked shifts may be provided. The current integer count subset is described below; broader checked/recoverable APIs remain open.

`f32/f64` use IEEE binary32/binary64. Basic arithmetic uses declared precision and round-to-nearest, ties-to-even. Preserve signed zero, subnormals, infinities and NaNs; overflow, underflow and division by zero follow IEEE semantics, not mandatory finite checks. Comparisons follow IEEE behavior; explicit total ordering is intended. Do not silently reassociate, contract multiply-add, flush subnormals or assume finiteness when that changes semantics. Explicit fused multiply-add is permitted. Relaxed numerical optimization is optional and deferred. Universal bit-for-bit arithmetic reproducibility is not promised, especially for NaN payloads, transcendental libraries, foreign environments and parallel evaluation. This differs from [bit-preserving representation operations](representation.md#primitive-encodings).

`bool` has no integer truthiness or implicit arithmetic. Unit has one value representing no meaningful payload. Never is uninhabited and describes computations with no normal return.

## Text

`char` is a Unicode scalar: U+0000–U+10FFFF excluding surrogates. Integer conversion validates this range; multiple-scalar character literals are invalid. Assignment, printability and Unicode noncharacter status do not determine scalar validity.

Owned strings and safe text views contain valid UTF-8. Arbitrary bytes are separate; conversion validates or explicitly requests lossy replacement. Literals require no inherent runtime heap allocation and borrowed views need not duplicate storage. Indexing and length use explicit byte, scalar or grapheme units; ambiguous integer indexing and a bare length operation are not initial contracts. Safe slices respect UTF-8 boundaries; unrestricted safe mutation through bytes is prohibited.

Ordinary text equality compares exact encoded content. Normalization, case folding and locale-sensitive comparison are explicit. Embedded nulls are valid and strings need not be null terminated. C-string conversion handles termination and embedded nulls explicitly; UTF-16/32 conversion is explicit. Full grapheme support and exact APIs remain future work.

## Product types and associated behavior

Structs, tuples and fixed arrays are core types. Direct aggregate construction is available where visibility permits. Required fields must be initialized; unknown and duplicate fields fail. There is no implicit zero/default initialization, including for Optional fields. Explicit defaults follow [constant materialization and its absent-Optional exception](constants.md#defaults). Incomplete values cannot escape into safe code. Constructors are ordinary associated functions, potentially fallible, with no required name or special incomplete receiver lifecycle.

Fields are private by default, preferably within the defining module; precise nested-module boundaries remain open. Type and field visibility are independent. Public fields permit access under ordinary permissions. Defaults do not permit external construction through private fields. Privacy protects an abstraction but does not prove its domain invariants. Getters/setters are optional ordinary methods; field access does not invoke arbitrary getter code. Computed properties and permanently read-only field modifiers are deferred.

Methods and associated functions use ordinary access conventions. Separate implementation blocks are preferred; multiple nonconflicting blocks are permitted. Inherent implementations are initially restricted to the defining module. Concrete methods dispatch statically; [interface resolution](abstraction.md#interfaces-and-coherence) governs ambiguity and explicit dynamic abstraction. General overloading and extension methods are not initial requirements.

Eligible compounds support copying, borrowing and complete owning destructuring, respecting visibility and [ownership transfer](memory.md#ownership-copy-and-movement). Custom-destructor field extraction is restricted initially. General partial moves and aggregate update syntax remain deferred; controlled extraction must account for all remaining cleanup.

Repeated array initialization evaluates a Copy initializer once for nonzero length, including length one; zero-length repetition does not evaluate it. Copy eligibility is still required. Independent element construction is explicit. No implicit cloning. [Execution](execution.md#cleanup-and-destruction) defines written initializer order and partial versus complete cleanup.

Public generated behavior—Clone, equality, hashing, formatting, serialization—requires explicit opt-in and valid capability contracts. Automatic safety/cleanup properties are distinct from behavioral derivation. Floating equality must not falsely promise reflexivity or total ordering.

## Sum types and matching

Simple and payload-bearing enums share a closed nominal sum mechanism. Each initialized value has exactly one active variant, with unit, positional or named payloads. Arbitrary integers are not enum values. Variants initially follow enum visibility; validated payload types or a private enum in a public wrapper can protect construction. Independent variant visibility is deferred.

Ordinary match is exhaustive, including nested alternatives. It evaluates the scrutinee once, examines arms in written order and selects the first successful pattern and guard; there is no fallthrough. Wildcards, nested structural, literal and alternative patterns are supported. Alternative bindings must have identical names, types and access modes. A guard runs only after structural success, returns bool, and inspects tentative bindings without consumption or invalidation. False guards continue matching. Guarded arms cannot supply guaranteed exhaustive coverage. Non-exhaustive matches are errors; provably duplicate/unreachable patterns should be diagnosed, initially preferably as warnings. Structural matching invokes no arbitrary extraction/comparison code.

Integer, bool, char and variant patterns are initial directions; string literal patterns and discrete integer/char ranges are intended. Floating and arbitrary user-defined patterns are deferred. [Branch compatibility](compatibility.md#inference) governs results; Never contributes no normal value.

Existing places match read-only by default. Mutable or consuming matching is explicit; new owned temporaries can transfer under ordinary rules. A consuming match owns its scrutinee but commits payload extraction only after arm selection. Failed guards leave it intact. Ignored owning subtrees become hidden arm-local owners at commitment. Visible and hidden owners establish in depth-first declaration order (arrays ascending), then use ordinary reverse-order cleanup at selected-arm exit. Outgoing owned results transfer before cleanup. Active payload borrows prevent invalidating variant replacement. Custom-destructor extraction remains restricted. Match/scrutinee/guard lifetimes follow [execution regions](execution.md#cleanup-regions).

Closed public enum additions may break exhaustive source matches. Explicit non-exhaustive API contracts are intended, requiring external fallback without third-party extension. Empty user enum syntax and general uninhabited analysis remain deferred; representation support for omitted alternatives does not settle those features.

Explicit numeric mappings use unique, compile-time-established values representable in the declared integer type; initially all variants must specify values and unit enums are prioritized. Numeric-to-enum conversion rejects unknown identifiers. A tag cannot generally reconstruct a payload variant. Explicit Known/Unknown wrappers may preserve external identifiers; no implicit Unknown variant is invented. Numeric mappings are separate from ABI and serialization. Bit flags are library abstractions with an explicit reject/preserve/discard policy for unknown bits. Untagged unions are a separate low-level facility requiring unsafe access or checked interpretation.

## Implemented explicit field defaults (v0.16)

Nominal fields may declare an explicit required initializer with `field: Type = value`.
Both ordinary and `copy struct` declarations support it; defaults do not confer Copy.
A construction may omit precisely those fields with declared defaults. Field-specific
materialization eligibility permits eligible fields in a destructor-bearing runtime
owner, while preserving recursive exclusion for the field's own type. There is no
implicit defaulting based solely on a field type having defaults. See the
[completion order, dependency rules and supported boundary](constants.md#explicit-aggregate-defaults-v016).
Optional types remain deferred, including implementation of the accepted absent-default
exception; the accepted contract above is unchanged.

## Implemented fieldless nominal enums (v0.21)

Module-level enums have one or more unique fieldless variants. `E::Variant` constructs
a fresh value with exact declaration and variant identity. Separate declarations
remain incompatible even with identical variant names and private native tags.
Variants belong to their enum's namespace, not the module value namespace; local
value shadowing does not redirect qualified type resolution. Forward declarations
are supported. Struct and enum names share the nominal namespace.

Ordinary enums are non-Copy; `copy enum` explicitly opts in. All fieldless variants
are eligible for constant materialization independently of Copy. Enum equality and
inequality inspect variant identity without consuming an existing owner; they return
bool and require exact nominal compatibility. They add no numeric operations,
ordering, integer conversions, truthiness or implicit default variant.

Payloads, matching/exhaustiveness, explicit numeric mappings, representation controls,
custom enum destructors, generic and empty enums, Optional and Result remain deferred.
The accepted sum-type contracts above continue to govern future implementation.
See [syntax](syntax.md#fieldless-enum-subset-v021) and
[inspection authorization](memory.md#implemented-enum-inspection).

## Optional values

Ordinary safe values, references and owning indirection are non-nullable. Optional is an ordinary generic ADT with absent and present alternatives; zero, false, empty and NaN can all be present. Nested states stay distinct. Contextual construction and injection follow [compatibility](compatibility.md#approved-adaptation); an absence literal means the outermost expected Optional's absence and needs context.

Presence must be established before payload access. Matching and conditional pattern matching provide that evidence; a bool presence query does not itself refine the source type. General flow-sensitive refinement is deferred. Assertion-style extraction panics on absence rather than constructing an invalid value. Unsafe unchecked extraction, if provided, is a distinct operation.

Lazy fallback evaluates its left operand once and its right only on absence. It yields the established payload type through approved compatibility, not an invented common type. Definite-value fallback and Optional-to-Optional selection are distinct. Mapping visits a present payload at most once and preserves layers; flat mapping/flattening combine layers explicitly. Filtering and selection are useful library operations with explicit ownership contracts. Ordinary eager arguments stay eager.

Optional chaining is intended: evaluate the receiver once, skip dependent accesses/arguments on absence, and flatten one Optional layer per step. That does not establish general flattening. Copy fields may be copied; non-Copy fields ordinarily yield borrowed access; newly produced results may be owned. General consuming field chains are deferred.

Optional owners own present payloads; Optional borrows do not own referents. Wrapper and payload borrows are distinct. Consuming fallback consumes the Optional on both alternatives; borrowed fallback must validate either origin. Taking replaces the wrapper with absence and returns the old Optional without cloning or destroying its transferred payload. Exchange can return the displaced Optional; clearing destroys its payload, assignment destroys the displaced value, swapping transfers complete values. All use [replacement and access rules](execution.md#assignment-and-reservations), not an exemption for active payload loans. Static capabilities depend on the complete instantiation, not current presence. [Errors](errors.md#results-and-propagation) owns absence propagation and its distinction from failure.

Foreign nullable pointers need trusted interpretation of whether null means absence or failure. Optional raw pointers preserve absent, present-null and present-non-null where null is a valid payload. See [pointer access obligations](memory.md#provenance-and-low-level-access).

### Implemented fixed-size array boundary

The implemented array subset uses the exact supported element type and evaluated length for structural identity, including distinct zero-length types. Version 0.13 accepts bounded required primitive expressions for lengths and indices; equivalent evaluated values identify the same shape or region. Arrays compose with forward-declared nominal structs and other arrays; references as elements and recursive by-value dependencies remain rejected, including zero-length dependencies. Complete contextual initializer lists and constant-index primitive access/borrowing are supported. Version 0.15 also supports contextual repetition `[expression; count]`: Copy is required at every count, zero does not execute the initializer, and positive counts execute it exactly once. Partial ownership and tuple/closure Copy implementation remain deferred. Structural arrays now derive Copy as described in the [memory contract](memory.md#implemented-copy-capabilities). The accepted Copy contract remains unchanged; see the current [syntax boundary](syntax.md#fixed-size-array-subset-v011).

## Implemented fixed-width integers (v0.19)

The compiler supports distinct `i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `i64` and
`u64` types throughout ordinary values, references, aggregates, required evaluation,
defaults, statics and runtime indexing. Signed N-bit ranges are -2^(N-1) through
2^(N-1)-1; unsigned ranges are 0 through 2^N-1. All are Copy. Checked arithmetic,
exact-width complement/bitwise operations, comparison and directly signed minimum
literals apply at every width. Unconstrained integers still default to i32 without
promotion. Platform integers, 128-bit integers and floating execution remain deferred.
The [conversion subset](compatibility.md#implemented-integer-conversions-v019)
introduces neither Boolean truthiness nor new ownership capabilities.

## Implemented shifts (v0.20)

Both shift operands independently support i8/u8/i16/u16/i32/u32/i64/u64. A count
must be mathematically nonnegative and strictly less than the left type's bit width.
The complete count is checked before truncation or machine count masking. Invalid
counts diagnose in required evaluation and panic at runtime. Left shift retains the
low N bits, including for signed operands, without arithmetic overflow failure.
Unsigned right shift fills with zeros; signed right shift extends the sign bit.
Thus i8(-3) >> 1 is -2, while ordinary division by two is -1. Counts of zero preserve
the value. These operators introduce no conversion, new numeric type or permission.

## Implemented payload enum boundary (v0.22)

Nominal enums now permit fieldless, positional and named payload alternatives.
Exact declaration and variant identity is independent of native tag encoding.
Every by-value alternative participates in recursive type validation; zero-length
arrays do not break a recursive dependency. Copy opt-in is verified type-wide,
while constant materialization is independent of Copy. Equality/inequality remains
limited to entirely fieldless declarations. See the [provisional matching syntax](syntax.md#payload-enums-and-basic-matching-v022)
and [ownership boundary](memory.md#implemented-payload-matching-and-cleanup-v022).
Optional/Result, generic enums, escaping payload borrowing, numeric mappings
and representation controls remain deferred, preserving their accepted contracts.

## Implemented advanced matching boundary (v0.23)

Nested enum, complete struct and exact-length array patterns compose with bool,
Unit and exact-type integer literal/inclusive-range patterns. Alternatives bind
identical names, types and access modes. Coverage is symbolic; guarded arms never
establish guaranteed coverage. The initial diagnostic policy rejects provably
redundant whole arms, without proving arbitrary guard conditions.

Existing places remain read-only by default. `match mut place` explicitly permits
exclusive arm-scoped payload references; `match move local` consumes a whole owner.
Fresh owned scrutinees follow consuming rules. A custom-destructor struct can move
whole into a binding or hidden owner, but cannot be structurally decomposed by a
consuming pattern. Ignored subtrees follow the cleanup rule above. This is complete
decomposition, not general partial ownership.
