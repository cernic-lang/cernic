# Representation and layout

Accepted TYPE-011.01–72, with initialization obligations located in [memory](memory.md#initialization-and-storage) and observable ordering in [execution](execution.md). Detailed algorithms, synthetic laboratory profiles and unsupported-query behavior are described separately in [experiment evidence](../architecture/experiments.md).

## Independent capabilities

Semantic values, storage representations and execution representations are distinct. Physical layout/optimization must preserve semantic identity and required observable behavior. Compiler-selected native layout is permitted within target, validity and semantic constraints; stronger guarantees require explicit representation contracts. Required materialized layouts and queries agree in their applicable compilation context, without universal cross-version ABI or portable native encoding guarantees.

**One capability never follows solely from matching layout or from another capability.** Establish Copy, Clone, destruction/trivial destruction, relocation, address stability, byte readability, arbitrary-bit-pattern validity, zero-representation validity, initialization, thread transfer/sharing and foreign compatibility independently, including conditional generic cases. [Memory](memory.md#ownership-copy-and-movement) owns Copy/movement semantics; ordinary behavioral promises cannot supply missing safety evidence. Safety-critical properties require compiler-verified or explicitly trusted contracts.

This rule applies uniformly to primitives, aggregates, sums, references and pointers. In particular, Copy does not grant arbitrary-byte validity; valid zero bits do not imply automatic default construction; pointer layout does not grant provenance-preserving reconstruction or access; native layout is not serialization. Explicit representation controls cannot bypass ownership, initialization, typed validity, lifetimes, provenance or authorization.

Initialized bytes alone do not make a valid typed value; complete semantic initialization does not make every padding/inactive byte initialized or readable. Application invariants do not automatically exclude physical encodings. Padding and native object bytes are not automatically valid ordinary byte exposure, hashing, equality or persistent formats. These are common boundaries, not separate weaker rules for each aggregate/pointer category.

## Primitive encodings

Addressable bytes have eight bits. Fixed-width unsigned integers use exact-width binary storage, signed integers two's complement, without internal padding. Initially supported native byte orders are conventional little/big endian and platform integer widths 32/64; this does not make pointer size equal to platform integer size. Fixed semantic identities do not collapse when target widths coincide.

| Primitive | Storage / valid representation |
|---|---|
| i8…i64, u8…u64 | Exact declared width; all bit patterns |
| isize, usize | Established platform integer width; all bit patterns |
| f32, f64 | Four/eight bytes, IEEE binary32/binary64; all stored patterns valid |
| bool | One byte, alignment one; only 0=false and 1=true |
| char | Four bytes, native scalar number; Unicode scalar range excluding surrogates |
| Unit | Zero bytes, alignment one, one empty value |
| Never | No valid initialized value; ordinary layout/aggregate treatment still deferred |

Other primitive alignments are target-specific while ordinary fixed sizes remain exact. Specialized bit-packed bool collections are separate abstractions. `char` storage is not UTF-8 encoding. All inhabited ordinary primitives have a valid zero representation; Unit's is empty. Never has none. Explicit primitive bit interpretation must establish valid destination encodings, checking restricted bool/char patterns and widths without silent truncation.

Explicit bit extraction/interpretation and representation-preserving transfers preserve supplied floating bits, including signed zero, subnormals, infinities and quiet/signaling NaN payloads. [Floating arithmetic](types.md#primitive-arithmetic) has different guarantees. Model byte round trips are not proof of native register/backend transfers.

## Layout arithmetic

Ordinary size is the complete physical extent, including trailing padding. Ordinary contiguous homogeneous stride equals complete size; specialized abstractions may define another explicit stride. Occupied extent can already contain internal padding and is not synonymous with semantic payload size.

Alignment is a positive power of two in target bytes within supported limits. Finalized size is divisible by alignment, respects target bounds and distinguishes occupied extent, internal padding and trailing padding. Validate layout before consuming it. Use checked rounding, addition, multiplication, offsets and extents; reject overflow or unrepresentability instead of wrapping, truncating or inventing layouts. General layout arithmetic permits alignment greater than unrounded occupied extent while preserving exact ordinary primitive sizes. Explicit over-aligned type controls remain future contracts.

For valid alignment a, padding is `(a - n % a) % a`; obtaining an aligned offset still requires checked addition. Padding alone can be representable when that addition overflows. Repeat layout validates element layout/target, logical count and checked `size × count`. Zero-sized elements retain alignment and count constraints; zero extent is not an unlimited count. In-range element index is less than count, with checked `index × stride`. Zero count and zero-sized elements differ. A half-open range fits only when `offset <= extent` and `length <= extent - offset`; empty-at-end may fit, beyond-end does not.

Target size representation, maximum object extent and maximum supported alignment are explicit and distinct from arithmetic width, pointer properties, allocator limits and available memory. Target-valid layout does not guarantee allocation or valid memory access. Invalid input/layout, overflow, target limitation, unsupported analysis and deferred representation require distinguishable outcomes. No production numeric limits are selected by the lab's implementation types.

## Structs, tuples and arrays

Ordinary compound values are inline, which does not mean stack-only. No mandatory object header, reference counter or dispatch metadata, and no hidden size-based heap allocation. Explicit owning indirection is available. Optimized placement must preserve observable contracts.

Native structs/tuples permit compiler-selected field placement; declaration-order physical placement and minimum storage size are not promised. Preserve semantic field/declaration and tuple positions independently of offsets. Layout uses established child layouts and checked placement, with natural aggregate alignment accommodating every field and a minimum of one. Nonzero fields occupy nonoverlapping complete extents; initial ordinary siblings cannot reuse another child's internal/trailing padding. Nested finalized layouts compose; queries retain semantic paths and checked accumulated offsets. See [execution ordering](execution.md#cleanup-and-destruction), not physical placement, for initialization/destruction.

Arrays use homogeneous contiguous storage, established element alignment and complete element size as stride. Keep array metadata compact rather than requiring one layout record per element. Empty ordinary aggregates may have zero size/alignment one. Zero-sized fields retain semantic identity and alignment without separate nonempty extents; general zero-sized place behavior remains open.

Concrete generic layouts require established representation-relevant arguments and consistent target/context. Do not invent layouts for unresolved arguments. By-value dependencies must be finite/resolvable; distinguish confirmed recursion, unresolved dependencies and exhausted analysis budgets. Zero-length arrays do not automatically remove element representation dependencies. Ordinary inline recursion without finite layout is rejected; indirection is explicit. Recursive cleanup need not be automatically iterative.

## Sum layouts and niches

Mutually exclusive payloads may share storage sized/aligned to accommodate the applicable child layouts using checked arithmetic. Semantic variant/declaration identity remains separate from tag/niche encodings. Explicit tags must distinguish represented alternatives unambiguously with sufficient capacity; width, values and placement are compiler choices unless stronger contracts apply. A recognized variant encoding alone does not prove active-payload validity. Inactive bytes do not define semantic equality.

Optional/Result use ordinary sum principles, preserving absence/presence and success/error distinctions. They need not allocate or use separate tags; neither guarantees payload-sized storage. Preserve all nested states. Initialization and lifecycle follow [semantic active state](memory.md#initialization-and-storage), not encoding alone.

Niche optimization may use **established physically unavailable payload encodings**, not arbitrary application invariants, unspecified padding or otherwise valid scalar patterns. Preserve unambiguous variant interpretation, separate enclosing validity from payload validity, and account compositionally for consumed niche capacity. Parent optimization must not erase provenance-bearing representation properties. Lifetime/loan/initialization invalidity alone does not create a pointer niche. No niche algorithm or globally smallest size is mandatory.

A single represented alternative may omit its tag. Verified uninhabited alternatives may be omitted while preserving semantic declaration identity; uninhabitedness alone does not establish ordinary layout. A finite alternative or Optional absence does not automatically discharge a recursive by-value dependency. General inhabitedness and the Never-plus-recursive-sibling case remain [open](../open-questions.md). Representation information preserves complete layout, semantic variant mapping, payload layouts and encoding strategy in the same context.

## Pointer representations

Safe references and raw pointers retain referent identity, access and applicable lifetime semantics independent of layout. Pointer storage size, alignment, address width and target properties are independent of platform integer properties. Thin or metadata-bearing categories can carry required metadata without a universal word count or layout. Pointer-storage alignment differs from referent-access alignment.

Safe references exclude null; raw categories may support an established null encoding. Nullability, address zero and all-zero representation validity are different properties. Function pointers and data pointers have independently established layouts; matching addresses/layout do not establish invocation or ABI compatibility. [Memory](memory.md#provenance-and-low-level-access) owns provenance, conversions, ending boundaries and access obligations.

Established indirection can break complete-layout dependency cycles while retaining semantic referent identity; finite pointer layout is not proof that a referent value can be constructed. Pointer niches follow the same evidence/capacity rule above and must retain applicable target/provenance properties. Explicit representation/foreign ABI controls, pointer-related object limits and general reconstruction mechanisms remain open.

### Current nested native implementation

The v0.10 backend recursively places children in declaration order at their natural alignment, preserving each child's complete extent and trailing padding. Checked relative offsets compose through nested references. An address-taken owner uses one coherent stack slot; accesses and later ownership transfer read its current payload. Internal calls recursively flatten primitive leaves in declaration order, omitting unit machine arguments. Owned aggregate returns use caller scratch slots; borrowed returns remain pointers. These are internal choices, not public layout or ABI promises.

Unit and all-unit aggregates still have semantic identity and destruction obligations. This backend reserves minimum physical storage for address generation; neither coincident nor distinct numerical addresses determine overlap. Definitions are bounded before layout/component/cleanup expansion as described in the [compiler notes](../architecture/compiler.md#nested-aggregate-representation-and-focused-review).

### Current fixed-array native implementation

Version 0.11 lays out array elements contiguously using the child's finalized size as stride and its natural alignment. Checked constant index offsets compose with nominal field offsets; reborrows apply only relative suffixes. An address-taken element belongs to the complete owner's coherent slot. All later reads, mutation, movement, calls, returns and destructor payloads observe that slot's current contents.

Unit has zero stride. Empty array layouts retain element alignment and reserve at least one aligned unit of internal address storage; arrays of such arrays use that finalized physical size as stride. This is separate from logical element payload and semantic identity. Nonempty all-unit arrays can have coincident element addresses; zero-length arrays cannot be indexed. A nominal child retains its complete padding/extent. No zero-payload adjustment changes a nonzero child's validated offset.

Internal scalar decomposition traverses elements in ascending index order and recursively uses declaration order for struct fields. Unit payloads are omitted. Owned array returns use caller-owned scratch with at least eight physical bytes even for zero components, with no extra semantic owner. References continue returning pointers. These are private implementation choices, not public ABI or representation promises; semantic element identities and destruction multiplicity never depend on addresses or flattened payload count.


### Native semantic Copy implementation

Version 0.12 copies recursively flattened semantic components rather than arbitrary object bytes. Addressable sources are read from coherent storage; scalar sources use their current component values. Projected reads select only the validated subobject, and reference-relative reads add only the relative suffix. Padding and unrelated fields are not read. Destinations receive independent values; shared storage is not substituted for owned copying. Unit payloads remain omitted and zero-component copies still establish independent semantic initialization. Existing private scalar argument, scratch-return and pointer-return conventions remain; no stable ABI or general bytewise-copy capability follows.

### Immutable static native data (v0.17)

Module static initializers are encoded through the same addressable layout routine as
ordinary native owners. Exact primitive widths, target byte order, field offsets,
complete array strides and natural alignment are preserved. The compiler fills its
encoded padding with zero; this is an implementation choice, not a source guarantee
that padding is observable or has a particular value.

Cranelift object-module definitions are immutable/non-writable, with private symbols.
Reference instructions resolve those symbols through object relocations and linking;
no compiler-process address enters a generated value. The existing native pointer
calling convention is unchanged. Windows may use intermediate `.refptr` relocations;
no particular section, address or public symbol ABI is promised.

Unit receives at least one byte of addressable backing. Empty arrays and aggregates
retain the existing minimum aligned storage rules, and nested layouts use those same
child extents. Safe zero-sized references do not use null. Distinct declarations and
zero-sized subobjects retain semantic identities independently of coincident offsets.
Physical extents, including padding and minimum backing, count toward the cumulative
[static-data budget](constants.md#static-resource-accounting).

## Checked runtime array addresses

Runtime-indexed owner storage uses the same addressable aggregate layout as ordinary borrows
and immutable statics. A referenced owner has one coherent representation: constant-index
access, dynamic access, whole copying/movement, calls, returns and cleanup observe the same
payload. Destructor receiver ABI inputs also initialize that representation when needed.
Element addresses use established field offsets and array strides after full-width bounds
validation. Unit and zero-sized elements still undergo logical bounds checks; minimum
addressable storage and semantic identity remain unchanged. Retained native destinations are
compiler-internal, never reference values that source code can copy or return.

### Implemented narrow integer storage (v0.19)

On supported x86-64 targets, integer payload sizes and natural alignments are 1, 2,
4 and 8 bytes for 8, 16, 32 and 64 bits. Signed values use two's complement.
Owners, projections, arrays and immutable data reuse one layout implementation;
writes touch only the selected width. For `PacketHeader { kind: u8, flags: u8,
length: u16, id: u32 }`, offsets are 0, 1, 2 and 4, size 8, alignment 4.
Static encoding uses target byte order and zero-filled padding, without making
padding values a language guarantee. Internal narrow arguments/results use explicit
sign/zero extension. Existing flattened aggregate arguments, hidden aggregate-return
scratch and native pointer returns are retained, without a public ABI promise.
Zero-sized backing rules are unchanged.

## Implemented fieldless enum representation (v0.21)

Every fieldless enum leaf, including a single-variant enum, uses a private unsigned
32-bit declaration-order tag beginning at zero. Its native extent and natural
alignment are four bytes; it counts as one represented component. These choices do
not grant arbitrary 32-bit patterns validity, integer conversion, public tag access,
a stable layout or a public ABI. Semantic identity is the declaration plus variant,
not the tag alone. No zero-sized or niche enum optimization is implemented.

Owner storage, aggregate layout, array strides, internal scalar arguments/results
and static encoding use the same checked native layout. Enum-containing aggregate
returns retain the existing scratch convention and references return pointers. Static
tags are encoded explicitly in target byte order with deterministic implementation
padding and read-only data definitions. Addressable owners use coherent storage;
comparison snapshots use the same width without becoming owned enum values.

## Implemented payload enum representation (v0.22)

Payload-bearing enums use the same private u32 declaration-order tag as fieldless
enums, followed by a naturally aligned union sized for the largest alternative.
Each alternative lays out its components in declaration order with complete child
extent and trailing padding. Checked offsets, strides and layout limits share the
ordinary native layout implementation. Unit components have no typed machine load;
the tag supplies addressable storage even for all-unit payload alternatives.

The internal transfer representation is initialized opaque u32 words over the
complete tagged union, including compiler-initialized padding and inactive bytes.
Construction and static encoding zero this backing before writing the tag and
active children. Whole transfers never reinterpret inactive bytes as typed payloads.
Selected payload access and destruction load only the validated active alternative.
Owned payload enum returns use existing caller-owned scratch; shared/exclusive
reference results remain pointer returns. Fieldless-only enum ABI remains unchanged.
These are private compiler choices, not byte readability, public tag values, stable
ABI, representation annotations, niche optimization or physical identity promises.

## Payload reference representation (v0.23)

Advanced matching preserves the private four-byte enum tag, maximum alternative
layout, initialized opaque transport words, field offsets and array strides.
Structural tests short-circuit before typed access to inactive payloads. A payload
reference is an ordinary pointer at the established payload offset, with the
existing reference calling convention. No runtime variant witness, loan table,
reference count or public ABI is added. Zero-sized payload references use existing
aligned addressable storage; semantic identity is independent of address equality.
Constants and static data retain exact typed active children and immutable emission.
