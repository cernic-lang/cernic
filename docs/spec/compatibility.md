# Inference and compatibility

Accepted semantics from TYPE-003/004, COMP-001 and their refinements. The restricted operand widening below replaces the original blanket prohibition on arithmetic promotion. [Types](types.md) owns identity; [memory](memory.md) owns authority and lifetimes.

## Inference

Inference is declaration-local and bidirectional within expressions. A binding's type is established at declaration, never by subsequent statements. Untyped delayed initialization is initially rejected. Named functions explicitly declare parameter and return types; omitted return type means Unit. Foreign contracts are explicit. Anonymous parameters/results may be inferred from context/body; insufficient context requires annotations, not invented generic parameters.

Explicit types and established local constraints take precedence over outer expected types, then defaults. Context may guide unresolved nested operations and literals, but cannot reopen established arithmetic, type choices or intermediate results. Unconstrained integers default to i32, floats to f64. Out-of-range integer literals fail rather than choosing a larger type; directly signed minimum literals are supported. Preserve sufficient internal precision before resolution. Float literals round directly to their intended format: ordinary rounding/subnormals are allowed, overflow to infinity fails, and nonzero-to-zero rounding is diagnosed with severity still open. Explicit infinity and NaN remain available.

New aggregates may receive field/element context; existing aggregates are not implicitly mapped. Empty collections, absence and unresolved generics need sufficient context. Without an expected destination, branches use identical established types or unique established evidence guiding unresolved literals, independently of branch order. Conflicting established numeric/nominal types do not invent a union, wider common type or erased abstraction. Expected destinations permit approved per-branch adaptation. Never contributes no normal result. Compatible borrowed structures can reconcile a valid region while retaining possible origins.

Generic inference uses explicit arguments and direct established structural evidence before expected results. Conflicting direct evidence fails: do not retry with speculative wrapping/conversions. Expected results may resolve remaining variables or adapt the completed call. Uniquely justified constraints can supply evidence; associated-type normalization does not imply arbitrary reverse inference. Verify declared bounds.

## Numeric compatibility

In initialization, assignment, arguments, returns and typed aggregate construction, implicit integer widening is permitted only when the complete source range fits the destination range. Unsigned→signed requires enough width; signed→unsigned and narrowing are explicit. Eligibility is type-based, never based on current value or optimizer knowledge. Platform-sized implicit losslessness must hold across the declared supported widths; the complete portable width set remains open. Actual target literal representability is a separate question.

f32→f64 is permitted, preserving finite values, signed zero and infinity; NaN stays NaN without a payload-preservation requirement. Integer/float crossings and float narrowing are explicit even if the specific value is exact.

Built-in same-type arithmetic retains its type. For mixed established operands, arithmetic and comparisons may widen one operand to the other's existing type only within the same numeric family, universally losslessly, in one unambiguous direction. No third type, magnitude promotion or destination-driven widening. Ambiguous directions, including distinct platform types with equal ranges, require clarification. Bitwise AND/OR/XOR require strict compatible types; shifts have their separate count contract; Boolean operations require bool.

Each operator resolves independently according to grouping. For established u8 `a` and `b`, assigning `a + b` to u32 does not prevent u8 overflow before result adaptation. `(a + b) + wider` cannot retroactively widen `a + b`. Unresolved literals can take context; established values are not literals. Lossless conversion does not imply a representable arithmetic result.

## Approved adaptation

Canonical order is exact compatibility first, then an approved direct adaptation, then at most one final Optional injection into an already established destination. This is bounded composition, not arbitrary conversion-graph search.

Implicit adaptations are infallible for valid inputs and nonallocating; source evaluation and platform resource limits remain separate. Only the defined sites and compositions apply, not every adaptation at every expression.

| Adaptation | Boundary |
|---|---|
| Lossless numeric widening | Established value sites or restricted built-in operand rules above |
| Known borrowed view | Infallible for valid inputs, nonallocating, with valid source access and actual dependencies |
| Lifetime shortening | Verified variance and permitted region; not exact identity |
| Exclusive descriptor to read-only | Verified reborrow by default; explicit move may request consuming restriction |
| Stored exclusive descriptor | Explicit reborrow or move; no hidden duplication of exclusive permission |
| Function item/captureless closure to pointer | Established compatible complete signature; no ABI or safety substitution |
| Optional injection | One layer after permitted payload adaptation; cannot infer unresolved generic arguments |
| Borrowed interface view | Intended with verified eligibility and preserved access/dependencies |

There is no implicit unwrapping, recursive injection, arbitrary Result wrapping, generic container mapping, signature-wide numeric adapter, resource fallback or user-defined implicit conversion hook. Contextual absence denotes outer absence, not raw null. Eligible pointer conversion does not manufacture a common function-pointer type for otherwise conflicting branches. Anonymous callable inference does not upgrade captures or default read access.

Compatibility independently verifies Copy/transfer, access, lifetime and capability obligations. It cannot introduce hidden Clone, sharing, allocation, consuming movement, stronger permission or lifetime extension. Expected mutable access cannot turn a read-only path into an exclusive one. Caller-visible explicitly moved owners remain required where [memory rules](memory.md#ownership-copy-and-movement) require them.

Track actual adapted storage: a widened numeric argument may be an independent temporary, not a reference to the original place. Its borrow cannot escape the temporary. Wrapper-place, descriptor-storage and carried dependencies remain distinct. Complete adaptation during source evaluation before the next sibling, except defined [reservation activation](execution.md#assignment-and-reservations). Conflicts include adapted arguments. Mutable numeric borrowing conversion and hidden copy-in/copy-out are prohibited.

## Explicit conversion and diagnostics

Infallible exact, fallible exact, wrapping, saturating and rounded conversions are distinct policies where meaningful. Avoid separate low-bit truncation and wrapping APIs when their contracts coincide. Exact float→integer requires finite integral input in range; rounding/truncation checks the resulting range. NaN fails unless an explicit replacement policy applies; infinity fails except under defined saturation. Rounded float narrowing can produce infinity, subnormal or zero; exact fallible alternatives are intended.

Parsing and bit reinterpretation are separate from value conversion. Representation operations follow [validity and capability evidence](representation.md#independent-capabilities); equal size is not enough. Foreign ABI compatibility is explicit. Domain wrappers may validate invariants through explicit conversion interfaces.

Retain constraint origins and explicit semantic adaptation information for diagnostics, constant evaluation and lowering. Distinguish identity mismatch, missing approved conversion, ownership transfer, access/lifetime failure, unsupported analysis and ambiguity. This need not mandate a particular IR or one universal Boolean compatibility API. Broader conversion APIs, advanced solver/callable variance and some interface adaptations remain [open](../open-questions.md).

## Implemented integer conversions (v0.19)

All eight fixed-width integer identities are implemented. Exact identity is checked
first. The complete strict implicit widening matrix is:

| Source | Destinations |
|---|---|
| i8 | i16, i32, i64 |
| u8 | u16, u32, u64, i16, i32, i64 |
| i16 | i32, i64 |
| u16 | u32, u64, i32, i64 |
| i32 | i64 |
| u32 | u64, i64 |
| i64 | None |
| u64 | None |

This applies at existing value adaptation sites. It never maps existing aggregates
or changes reference referent identity. Arithmetic/comparison may widen one established
operand to the other's type; strict bitwise matching remains. No third type is chosen.

The provisional `T.checked(e)` evaluates `e` once with independent operand typing,
then accepts exactly the mathematical values representable by T. Failure is a required
expression diagnostic or runtime abort-only panic, not a recoverable fallible API.
`T.wrapping(e)` reduces modulo 2^N and interprets the resulting N-bit pattern using
T's signedness. `T.saturating(e)` clamps to T's mathematical minimum/maximum.
Every ordered integer pair supports all policies, including identity. None suppresses
operand evaluation failures. Established u8 operands still overflow in
`u16.checked(a + b)`; `u8.wrapping(300)` is 44; wrapping i8 negative one to u64
produces u64::MAX. Parsing, bit reinterpretation, recoverable APIs and floating
conversions remain separate capabilities; the broader policy distinctions remain.

## Implemented shift operand typing (v0.20)

Shift result identity comes exclusively from its left operand. Count typing receives
no left or destination type evidence, and count types provide no evidence for the
left. Applicable outer context may guide unresolved left literals/operations; an
established left type is retained before ordinary result adaptation. For u8 `x = 0x80`,
`let y: u16 = x << 1;` yields zero after the u8 shift and widening. Explicitly widening
the left first, `u16.checked(x) << 1`, yields 256. Count operands may differ in both
width and signedness without implicit common-type conversion. Existing arithmetic,
strict AND/OR/XOR, conversion and aggregate compatibility rules are unchanged.

## Implemented enum compatibility

Fieldless enum compatibility requires the same nominal declaration. Variant name,
ordinal, machine width and initializer equality provide no adaptation. Equality and
inequality accept two values of that exact enum and return bool, independently of
Copy; all integer operations/conversion policies and ordering reject enums. A private
comparison observation cannot be converted back to an enum or a source integer.
Existing aggregate and reference compatibility preserves exact enum identities.
