# Syntax and source notation

The language name **Cernic** and source extension **`.cernic`** are accepted. The full grammar is provisional. Historical examples illustrate semantics; they are not parser conformance fixtures.

Rust-inspired `fn`, `let`, structs, explicit `move`, read/mutable/owning receiver notation, `Optional`, `Result`, propagation markers, interpolation and optional semicolons are candidate spellings. The names of primitive semantic categories and the contracts in [types](types.md) do not settle all lexical details. Operator overloading must preserve the fixed operator precedence and associativity once those are specified; user-defined new operator symbols are not an initial feature.

A frontend slice should document exactly what it parses and diagnose unsupported syntax. It must not turn an illustrative spelling into a new ownership, allocation or conversion rule.

## Implemented frontend subset

The initial frontend accepts the following provisional grammar. This is an implementation subset, not a replacement for the accepted semantic contracts or the full future grammar.

```text
file       = (function | struct_declaration | enum_declaration | destructor | constant_declaration | constant_assertion)* EOF
constant_declaration = "const" name ":" primitive_type "=" expression ";"
constant_assertion = "const_assert" "(" expression ")" ";"
destructor = "drop" struct_name "(" name ")" block
struct_declaration = ["copy"] "struct" name "{" field ("," field)* [","] "}"
enum_declaration = ["copy"] "enum" name "{" name ("," name)* [","] "}"
variant    = enum_name "::" variant_name
field      = name ":" primitive_type
function   = "fn" name "(" [parameter ("," parameter)* [","]] ")" "->" type
             ["from" name] "{" statement* "}"
parameter  = name ":" type
primitive_type = "i8" | "u8" | "i16" | "u16" | "i32" | "u32" | "i64" | "u64" | "bool" | "unit"
referent   = primitive_type | struct_name | enum_name
type       = referent | "&" ["mut"] referent
statement  = ("let" | "var") name ":" type ["=" expression] ";"
           | name "=" expression ";"
           | call ";"
           | "drop" expression ";"
           | "return" [expression] ";"
           | block | if_statement | while_statement | loop_statement
           | "break" ";" | "continue" ";"
block      = "{" statement* "}"
if_statement = "if" expression block ["else" (block | if_statement)]
while_statement = "while" expression block
loop_statement = "loop" block
call       = name "(" [expression ("," expression)*] ")"
conversion = integer_type "." ("checked" | "wrapping" | "saturating") "(" expression ")"
integer_type = "i8" | "u8" | "i16" | "u16" | "i32" | "u32" | "i64" | "u64"
integer_literal = decimal | hex | binary | octal
primary    = integer_literal | "true" | "false" | name | call | conversion | variant
           | "(" expression ")"
```

Identifiers use ASCII letters/underscore followed by ASCII letters, digits or underscores; keywords are reserved. Integer literals use decimal digits or lowercase `0x`, `0b`, `0o` prefixes, with optional single underscores strictly between radix-valid digits; see the [literal subset](#integer-literals-and-shifts-v020). Files are UTF-8; comments may contain Unicode. ASCII whitespace, `//` comments through end of line, and non-nesting `/* ... */` comments are supported. Unterminated block comments are errors. Broader identifier and literal syntax is deferred.

Expression precedence, highest first: calls/projections/parentheses; unary `- ! ~` (with existing prefix borrowing, dereferencing and movement relationships); `* / %`; `+ -`; `<< >>`; `< <= > >=`; `== !=`; bitwise `&`; bitwise `^`; bitwise `|`; logical `&&`; logical `||`. Binary operators associate left; unary operators nest right. Assignment is only a statement. Logical AND and OR remain distinct short-circuit AST operations; both operands must be statically valid. Arithmetic and relational operators require integers; equality accepts compatible integers, Boolean operands or exact same-type fieldless enums; Boolean operations require `bool`. Version 0.15 adds the Unit literal `()`; Unit equality remains unsupported.

Functions require explicit parameter and return annotations and an explicit return on every structurally reachable exit, including unit functions. Omitted return annotations, though defined as Unit by the broader compatibility contract, are not parsed in this subset. There is no trailing-expression return. Calls may refer to later functions or recurse; checking imposes no entry-point requirement.

Parameters and `let` bindings are immutable; `var` permits reassignment. Each local has an explicit type and optional initializer; it becomes visible after its declaration, with an initializer checked before introducing the new binding. Parameters share the function body's outer scope. Duplicate function names and duplicate bindings within one scope are errors. Nested blocks and branch bodies introduce scopes; inner bindings may shadow outer ones with distinct identities. A shadowing initializer can refer to an already-visible outer binding of the same name. Scope exit restores outer visibility; inner bindings cannot escape their scope. Assignment resolves the visible binding; CFG analysis checks initialization history and mutability. Calls resolve local names first and reject a local value used as a callable; functions are not first-class values in this subset.

`if` is a statement, not an expression. Its condition must be `bool`; branch bodies require braces, with optional `else` or `else if`. Neither conditionals nor standalone blocks require a following semicolon. Else-if conditions are evaluated in written order only on the applicable path. Both sides of a conditional must lack normal completion to eliminate fallthrough; an if without else may fall through. A subsequent reachable return can complete the remaining paths. Structural reachability does not evaluate constant conditions: `if true { return 1; }` alone does not satisfy the return requirement. Unreachable source is still parsed and semantically checked, without an unreachable-code warning in this milestone, but produces no IR instructions and cannot create a reachable exit. Matching remains unsupported.

`while expression { ... }` and `loop { ... }` are statements with braced, lexically scoped bodies. A while condition must be `bool`; no integer-to-Boolean conversion exists. `break;` exits the innermost enclosing loop and `continue;` restarts its condition evaluation (while) or body (loop). Both require semicolons and are invalid outside a loop, including in unreachable source. Labels, break values, value-producing loops and `for` remain unsupported. Nested loops, branches and standalone blocks compose within the existing statement-depth limit.

The current structural analysis conservatively permits zero iterations for every while loop, including `while true`; this does not change its runtime condition semantics. An unconditional loop has reachable normal completion only through a structurally reachable break targeting that loop. Unreachable breaks and inner-loop breaks do not establish outer-loop exits. Return leaves the function; continue does not leave the loop. Non-completing paths need no return value, but reachable normal function completion still requires an explicit return, including for unit functions. This is structural reachability, not constant evaluation or termination analysis.

A loop-local declaration retains one static binding identity and executes its initializer each time control reaches it. Reentry initializes a fresh scope instance, including immutable bindings; it is not assignment to the preceding iteration's value. Duplicate declarations, shadowing, visibility and assignment mutability follow ordinary lexical-block rules. The [execution contract](execution.md#loops) defines iteration ordering and exits.

Integer literals use established operand evidence and applicable binding, assignment, argument or return context before defaulting to `i32`, as specified by [compatibility](compatibility.md). Directly signed minimum literals such as `-2147483648` are valid; an out-of-range positive literal inside `-(2147483648)` is not the directly signed exception. Negative unsigned contexts are rejected. For the eight supported fixed-width integers, implicit widening follows complete range inclusion; see the [implemented matrix](compatibility.md#implemented-integer-conversions-v019). Mixed integer arithmetic/comparison may use one operand's existing type through those lossless conversions, never a third type or a destination-driven change to an established operation. Implicit narrowing, implicit signed-to-unsigned conversion, and mixed `i64`/`u64` arithmetic are rejected. Explicit policy conversions are described below. General inference, general casts and optional constant folding remain unsupported. Required primitive evaluation in lengths and indices follows the same typing rules; ordinary runtime arithmetic remains native checked execution.

Diagnostics retain byte spans and display filename, line, Unicode-scalar column, source text and an underline. Checking stops at the first lexical, syntax or semantic error. To diagnose excessive recursive syntax before stack exhaustion, the current parser bounds combined recursive expression, statement and type nesting at 64, and resulting expression AST depth (including flat left-associated chains) at 128. Ordinary expressions retain a 512-node limit; required expressions permit 4096 nodes with additional [constant work budgets](constants.md#implemented-required-evaluation-v013). These are frontend resource limits, not language semantics.

## Initialization and ownership subset

`let x: T;` and `var x: T;` declare active bindings without values. Assignment completes initial construction only after evaluating the RHS. Reads require definite initialization. Immutable bindings can initialize once per dynamic instance, including mutually exclusive branch initializations; moving out does not restore eligibility. Mutable bindings can initialize, replace, or reinitialize, including when incoming paths disagree about current value existence. An unused vacant binding may leave scope. New loop-body entries reset binding history; outer bindings retain it across iterations.

Top-level `struct Name { field: Type, ... }` declares a nominal non-Copy type with at least one uniquely named primitive, unit, supported array or nested nominal field. Forward type references are supported: identities are established before fields are resolved. Direct and indirect recursive by-value graphs, including unused cycles, reference fields and empty structs are unsupported. Version 0.12 adds the provisional explicit Copy opt-in described below. Type names form a separate namespace from functions/locals; primitive type names cannot be redeclared. All declarations share the current module boundary.

`Name { field: expression, ... }` constructs a complete new owner. Every field must occur exactly once; expressions evaluate in written order with field type context and existing widening rules. A name followed by `{ identifier :` starts construction; otherwise a brace starts the enclosing statement body. This narrow lookahead disambiguates conditions without changing expression precedence. Empty construction is not supported because empty structs are excluded.

`owner.inner.field` reads a primitive leaf without consuming the complete owner. Every path component is resolved against its nominal or array type. The base must be an initialized local or parameter, optionally parenthesized. Intermediate aggregates may be borrowed or traversed but cannot be extracted as owned values. Temporary projections, field moves, aggregate-field replacement and aggregate equality remain unsupported. Direct primitive writes require an initialized mutable whole owner.

`move place` has unary precedence (like `!`) and requires a whole local or parameter, optionally parenthesized. It invalidates the source immediately, even for Copy primitives, and permits immutable owners. Existing non-Copy places require explicit movement; new construction and owned call results transfer directly. Function parameters own transferred arguments, and returning an existing non-Copy owner requires `move`. Arguments evaluate left to right, so a later argument cannot use an earlier moved owner. A whole assignment destination is protected throughout RHS evaluation: both `p = move p` and `p = transform(move p)` are rejected by resolved identity. Copy self-assignment remains valid.

Unreachable source still receives parsing, type, name and structural checks, including Copy eligibility and move operand restrictions. CFG-dependent initialization, move-state and repeated-initialization diagnostics apply only to reachable operations; unreachable operations cannot affect reachable facts. No constant-condition refinement is performed.

## Destruction subset

`drop Resource(self) { ... }` associates one destructor with a supported nominal struct. It may precede or follow the struct. Unknown/primitive targets and duplicate associations are errors. The receiver name is a local name, not special expression syntax. Destructor bodies complete as unit, either by reaching the closing brace or by an explicit unit return. Ordinary functions still require explicit returns.

The receiver has restricted lifecycle access, not owned-parameter semantics: nested primitive fields may be read and passed to ordinary functions. The complete receiver cannot be copied, moved, returned, passed as an owned argument, assigned or explicitly destroyed. Field moves, field assignment, references and addresses remain unsupported. Ordinary local owners, calls, branches and loops inside destructors follow the usual rules, including cleanup; the receiver is never automatically destroyed again.

`drop place;` accepts a definitely initialized whole local or parameter of any supported type, with optional parentheses. It ends the value lifetime, including for primitives and structs without custom destructors, while preserving binding initialization history. It permits immutable owners; only mutable bindings can subsequently reinitialize. Vacant, moved-from, already destroyed, protected and receiver operands are rejected. Fields and arbitrary temporary expressions are not eligible operands. `drop` is a statement; the IR independently rejects destruction of protected destinations. Dropping a reference ends that descriptor, not its referent.

Remaining owners with custom or recursively contained destruction obligations are cleaned at normal scope exits; [execution](execution.md#cleanup-and-destruction) defines ordering, conditional cleanup, replacement and abort behavior. A discarded owned call result is destroyed at its expression-statement boundary. Test recording is not a production source facility: the native test harness instruments an ordinary helper only in test builds.

## Borrowing subset (v0.11)

The approved provisional annotations `&T` and `&mut T` describe shared and exclusive references to a primitive, supported nominal struct or fixed-size array. Local declarations, function parameters and function results accept these types. References are non-nullable; reference fields, references to references, raw pointers and named lifetime parameters are unsupported.

`&place` and `&mut place` borrow a whole initialized local or owned parameter; an exclusive borrow requires a mutable owner. `*reference` reads a primitive referent, and `*reference = expression;` mutates it through an exclusive reference. The reference binding may be immutable: binding reassignment and referent mutation are distinct permissions. Borrow and dereference operators have unary precedence, like `!` and `move`, above multiplication; field access binds more tightly. They share the existing expression depth and size limits. Borrow operands and reference access operands must be named bindings, optionally parenthesized, except for explicit reborrowing and the supported field projections below.

Shared references copy implicitly. Existing exclusive references transfer only with `move`; calls do not automatically reborrow. `&*parent` derives shared access from either capability, and `&mut *parent` derives exclusive access only from an exclusive parent. Whole owner movement and destruction through a dereference are unsupported.

For a reference to a struct, `reference.field` reads a primitive field and `reference.field = expression;` writes through an exclusive reference. Field and constant-index access are the supported automatic dereference conveniences. Direct `owner.field = expression;` also permits primitive mutation of an initialized mutable owner. `&owner.field`, `&mut owner.field`, `&parent.field` and `&mut (*parent).field` support resolved paths ending in a primitive or aggregate referent, for example `&mut parent.origin.x` or `&parent.origin`. Whole-aggregate dereference is supported for Copy referents in v0.12; aggregate replacement through references and temporary projections remain unsupported. Restricted destructor receivers cannot be borrowed; ordinary destructor locals may be borrowed.

Reference bindings obey ordinary delayed initialization, immutable initialization history, mutable reassignment, movement and scope rules. The [memory subset](memory.md#implemented-static-borrowing-subset) describes loan lifetimes and conservative restrictions. [Execution](execution.md#assignment-and-reservations) governs evaluation and destination protection.

### Explicit borrowed-return notation

Every reference result requires exactly one origin clause after its type, including functions with only one input: `from parameter`, a projected parameter path, or a resolved static origin supported in v0.17. The name resolves before bodies are checked, parameter-first and then to a module static. `from` is contextual at this location and remains an ordinary identifier elsewhere. Function parameter lists also accept a trailing comma. Non-reference results cannot carry this clause; multiple origins are rejected.

```cernic
fn identity(value: &i32) -> &i32 from value {
    return value;
}
fn derive(value: &mut i32) -> &mut i32 from value {
    { let child: &mut i32 = &mut *value; return move child; }
}
fn view(value: &mut i32) -> &i32 from value {
    return &*value;
}
```

The clause declares a relationship, not a conversion. Unprojected referents must be identical, including nominal identity; projected results must exactly match the final primitive or nominal referent reached through the borrowed input. Exclusive results require exclusive inputs. Returning an existing exclusive descriptor requires `move`; a fresh reborrow or call result transfers directly. Attenuation requires an explicit shared reborrow. `fn origin(p: &Rectangle) -> &Point from p.origin { return &p.origin; }` and `from p.origin.x` are supported. Invalid intermediate paths and projections from owned or primitive inputs are rejected. Contracts do not infer origins or implicitly reborrow. See the [memory contract](memory.md#explicit-borrowed-return-contracts).

Nested construction evaluates supplied initializers in written order. Completed non-Copy children retain their ownership while later initializers call functions or branch; existing owners require `move`, fresh results transfer directly. Excessive nominal graphs and projection paths produce controlled diagnostics under the documented [compiler budgets](../architecture/compiler.md#nested-aggregate-representation-and-focused-review), independently of the existing expression limits.

## Fixed-size array subset (v0.11)

`[T; N]` is a structural type: identity requires identical element types and lengths. Supported elements are primitives, unit, nominal structs and arrays. Reference elements are rejected even when N is zero. Version 0.13 lengths and indices accept the existing expression grammar, restricted to [eligible required primitive expressions](constants.md#implemented-required-evaluation-v013). Their evaluated integer result must be nonnegative; negative signed intermediate values are allowed. Runtime binding names, calls and binding-dependent `.len` remain ineligible in required contexts. Ordinary runtime indexing is supported in v0.18 as described below; slices and array-wide conversions remain unsupported. Checked evaluation and shared aggregate budgets reject unrepresentable or excessive definitions before expansion. Mixed recursive by-value dependencies are rejected, including through zero-length arrays and in unused definitions.

An initializer list such as `[10, 12, 20]` requires an established expected array type from a binding, assignment, argument, result or containing initializer. It must contain exactly N compatible expressions; a trailing comma is permitted. `[]` requires an expected zero-length array type. Expected types propagate into nested lists and permit existing primitive widening for individual initializers. Existing arrays do not convert element by element. Initializers execute left to right, with completed child ownership retained through later calls and control flow.

Version 0.12 implements structural array Copy when the element type is Copy, including at length zero. Existing non-Copy arrays require explicit movement; fresh array results transfer directly. Movement, initialization, replacement and destruction remain complete-owner operations; contained Copy aggregates may be copied, but contained aggregates cannot be moved, independently replaced or explicitly destroyed.

Constant projections compose as `matrix[1][0]` or `polygon.vertices[2].x`. Every step is kind-checked and statically bounds-checked, including through references; a zero-length array cannot be indexed. Primitive leaves may be read or written under existing initialization, mutability, loan and destination-protection rules. Intermediate arrays/structs may be borrowed. Examples include `&mut values[1]`, `&mut (*parent)[0]` and `fn row(m: &mut [[i32; 2]; 2]) -> &mut [i32; 2] from m[1] { return &mut m[1]; }`. Contracts require the exact declared input/path and final type; matching element types do not excuse different indices. Temporary projections and ownership extraction through references remain unsupported.

`values.len` produces a type-derived `u64` constant only for a lexically active named array binding or an initialized named array reference descriptor. Named owned arrays may be vacant, moved-from or explicitly destroyed; the binding must remain in scope. Reference descriptors must be initialized and neither moved nor destroyed. The query reads no payload or pointer, creates no loan and does not extend an existing loan. Parenthesized names follow the existing place grammar. `container.values.len`, `matrix[0].len`, `(*reference).len` and `make().len` are deferred. Length is not assignable, borrowable, movable or destructible; ordinary nominal fields named `len` retain their normal behavior. These are current grammar/validation boundaries, not permanent prohibitions on broader type-only queries.

## Ergonomic questions retained from practical programs

Compare notation against binary decoding, collection growth, streaming, configuration parsing, resource completion and callbacks. Investigate field initialization shorthand; exclusive receiver and move notation; repetitive error mapping; Optional extraction/conversion; eager versus lazy validation; reserved-capacity insertion; borrowed-to-owned conversion; completion coordination; scope guards/defer; closure captures; generic callable signatures; lifetime elision; stateful callable completion; and source-owning abstractions. These are questions, not accepted syntax or library APIs.

Prefer readable, composable notation that exposes semantic costs. Grammar convenience must not add hidden copying, stronger capture modes or altered sequencing. Exact syntax decisions should follow concrete parser and diagnostic examples.


## Copy syntax and supported reads (v0.12)

`copy struct Point { x: i32, y: i32 }` is the provisional nominal opt-in. `copy` is contextual only immediately before a top-level `struct`; it remains available as a function, type, field or binding identifier elsewhere. Ordinary `struct` declarations retain their non-Copy default. Every opted-in field must be Copy and the type must have no destructor; invalid declarations are errors, including unused declarations and dependencies declared later.

Eligible arrays and opted-in nominal structs support ordinary whole-binding reads, mixed field/index reads and explicit dereferencing through initialized shared or exclusive references. Each read produces an independent owned value with exact type identity. An aggregate projection reads the complete projected region. Existing place grammar, bounds, owner initialization, descriptor state, loan and destination-protection rules apply. Non-Copy subobjects and referents cannot be extracted by value. Whole-value Copy arguments, returns, assignment and repeated construction operands are supported; explicit `move` retains its source-invalidation meaning. `.len` is unchanged. No implicit conversions, partial ownership or aggregate-subobject replacement are added. See [Copy semantics](memory.md#implemented-copy-capabilities).

## Named constants, assertions and bitwise operations (v0.14)

Provisional module syntax is `const NAME: Type = expression;` and `const_assert(expression);`, with mandatory annotations, initializers, parentheses for assertions, and terminating semicolons. Declarations can precede, follow or separate functions and structs. Uppercase names are conventional. The five supported constant types are `i32`, `i64`, `u32`, `u64` and `bool`; the `primitive_type` grammar above is further restricted accordingly. Local declarations/assertions, custom assertion messages, inferred constant types, visibility/import syntax and cross-module lookup are deferred.

Constants and functions share the module value namespace; types remain separate. Constants may reference later constants. A single lexical resolution pass supplies identities for ordinary expressions, required lengths/indices and return-contract indices. Parameters inhabit the function scope, including all signature annotations and return contracts (regardless of parameter order). Local binding annotations and initializers resolve before introducing that binding; nested scope exit restores the outer identity. Runtime bindings shadow constants in required contexts and are then rejected as ineligible, never silently bypassed. A constant is a value definition, not a declaration place: assignment, movement, destruction and both forms of direct borrowing are rejected in this subset. Materialized locals have normal initialization, movement, borrowing and cleanup rules. Future shared-borrow materialization and eligible non-Copy constants retain their accepted contracts.

Binary `& | ^` require identical established integer operand types; they reject bool, references and aggregates. Unresolved literals receive ordinary operand/context evidence. For `MASK: u32`, `MASK | 16` executes as `u32` even at a `u64` destination, where the completed result can widen. A `u64` destination cannot make `u32 | u64` valid. Unary `~` requires an integer and preserves its width/type before destination adaptation; `!` remains Boolean negation. Fixed-width bit patterns are preserved without arithmetic overflow checks. Both binary operands execute in written order. Prefix `&value` and `&mut value` remain borrowing, and `&&`/`||` remain short-circuit tokens. Because equality binds more tightly than bitwise AND, write `(flags & MASK) != 0`. Shifts and literal bases are described below; general casts remain deferred.

See [constant evaluation](constants.md#named-primitive-constants-and-assertions-v014) for dependency, assertion, typing and budget rules.

## Aggregate constants, Unit and repetition (v0.15)

The existing module `const NAME: Type = expression;` syntax now accepts Unit, eligible nominal structs and eligible fixed arrays, including nesting. Provisional `()` produces `unit` in both ordinary and required expressions; `(expression)` remains grouping. No tuple syntax, Unit equality or new conversions are introduced.

Required expressions additionally accept complete struct construction, contextual explicit array lists, repetition and built-in field/index projections. Fields evaluate in written order and are stored by canonical field identity. Missing/duplicate/unknown fields and shape/type mismatches reject. Array literals and repetition retain the requirement for an expected array type; no new aggregate inference or general temporary projection support is added. Required projections may inspect eligible construction expressions with established types, such as `Point { x: 42 }.x`. Ordinary projection materialization is restricted to resolved named-constant roots (including grouping and nested fields/indices).

`[expression; count]` requires a constant nonnegative integer count and an expected array type with that exact length. The element type must be Copy at **all** lengths. A nonzero count evaluates/adapts the initializer once, then duplicates the resulting Copy value. Zero never executes the initializer, but names, typing and applicable ownership validity still receive static checking. Required repetition also checks complete eligibility and conservative dependencies at zero. `[ORIGIN, ORIGIN]` can independently materialize a non-Copy constant twice; `[ORIGIN; 2]`, `[ORIGIN; 1]` and `[ORIGIN; 0]` require Copy.

Constant declarations and projections have no place or persistent address identity. Direct or grouped assignment, move, drop and borrowing of them remain rejected. A materialized local has the ordinary rules for its type; non-Copy owner reads and partial movement remain restricted. Shared-borrow materialization is still deferred. Nominal fields named `len` remain ordinary fields; this milestone does not broaden the existing array `.len` boundary.


## Explicit aggregate default syntax (v0.16)

```text
field_declaration = name ":" type ["=" required_expression]
struct_declaration = ["copy"] "struct" name "{" field_declaration
                     ("," field_declaration)* [","] "}"
construction = struct_name "{" [name ":" expression
               ("," name ":" expression)* [","]] "}"
```

For example, `struct S { x: i32 = 42, marker: unit = () }` permits `S {}` or
`S { x: 7 }`. A field without an initializer remains mandatory. Default expressions
use the required-expression parser and limits, not the smaller ordinary-expression
node cap. They resolve at the declaration, not at the construction site. Function
parameters still have no defaults and all field types remain explicit.

Empty construction is recognized in value contexts and inside expression delimiters.
In an undelimited `if`/`while` condition, an immediately following empty brace pair
remains the condition's block unless a projection follows it. This preserves existing
`if flag {}` and `while flag {}` programs, including subsequent dereference assignments.
Calls such as `if enabled(S {}) { ... }` are unambiguous. Parsing a projection does
not extend the existing semantic boundary for runtime temporary projections.

The [default contract](constants.md#explicit-aggregate-defaults-v016) specifies module
resolution, mandatory validation, exact omission rules, fresh materialization and
written-explicit-then-declaration-default completion order. The syntax is provisional;
it introduces no tuples, implicit defaults, update expressions or Optional syntax.

## Immutable static syntax (v0.17)

```text
static_declaration = "static" name ":" type "=" required_expression ";"
return_origin = "from" (borrowed_parameter | static_name) projection*
```

`static` is contextual only at module declaration position. It remains an identifier
for functions, types, fields, parameters and locals elsewhere; no new lexer keyword
reserves those existing names. Local declarations beginning `static NAME: ...` and
`static mut ...` are rejected. Explicit types and initializers are mandatory.

Shared borrowing accepts a static root with grouping and existing bounded field/fixed-index
paths: `&CONFIG`, `&((CONFIG.port))`, `&CONFIG.values[2]`. The same paths may appear in
exact `from` contracts. A parameter of the origin's name takes precedence over a module
static. Static origins require shared results with the exact projected referent type.
There are no implicit borrows or direct static value/length queries. See the
[implemented contract](constants.md#immutable-static-storage-v017).

## Implemented checked runtime indexing (v0.18)

Ordinary local-owner and named-reference projections accept `array[index_expression]`:
`i32`, `i64`, `u32` and `u64` indices, calls, grouping, dereference and nested accesses.
Mixed field/fixed/runtime paths retain the 64-step limit. Eligible required indices remain
compile-time evaluated and canonical; invalid required evaluation never falls back to
runtime. Resolved runtime bindings shadow constants. Runtime-dependent indices use ordinary
expression typing and arithmetic; their complete ordinary expression has a 512-node limit.
Required index expressions retain their 4096-node limit and cumulative parsing/evaluation budgets.

Copy selected values can be read, including primitive fields in non-Copy elements. Authorized
mutable owners and exclusive descriptors support primitive subobject writes, including the
existing Unit assignment behavior (evaluate/check/protect, with no payload store).
Each index executes once and is bounds checked before the next index; assignment establishes
and protects its exact destination before the RHS. Bounds panic is abort-only. Static storage
is accessible through existing shared descriptors, not by direct static indexing.

Runtime persistent borrowing/reborrowing, runtime return-contract paths, partial movement or
destruction, aggregate-subobject replacement, dynamic array types, slices, general temporary
projection and pointer operations remain deferred. Required type lengths, repetition counts,
constants, defaults, statics and return contracts retain their previous eligibility rules.

## Integer conversion subset (v0.19)

The provisional syntax is `IntegerType.checked(expression)`,
`IntegerType.wrapping(expression)` or `IntegerType.saturating(expression)`, with
exactly one operand. Conversions are primary expressions; nesting, grouping and
ordinary operator precedence apply. The destination resolves in type context,
independently of local value names. The operand receives no destination context.
`u8.wrapping(300)` therefore converts an `i32` value. An outer expected type cannot
change the operand's established operation type.

`checked`, `wrapping` and `saturating` remain ordinary identifiers. A local value
named `u8` and its field `u8.checked` remain valid; the additional parenthesized
form is dedicated conversion syntax, not method dispatch. New primitive names
are reserved as nominal type names, like the existing primitive names. Value and
field namespaces remain separate. Unknown policies, missing/multiple arguments,
noninteger destinations and noninteger operands reject. No general methods,
associated functions or Boolean conversions are added by this conversion syntax.
See [conversion semantics](compatibility.md#implemented-integer-conversions-v019).

## Integer literals and shifts (v0.20)

The provisional literal grammar is:

```text
decimal = digit ("_"? digit)*
hex     = "0x" hex-digit ("_"? hex-digit)*
binary  = "0b" binary-digit ("_"? binary-digit)*
octal   = "0o" octal-digit ("_"? octal-digit)*
```

Hex digits accept either case; prefixes are lowercase. Leading decimal zeros remain
decimal. Separators cannot lead, trail, repeat or follow a prefix. A digit-led ASCII
alphanumeric/underscore candidate is validated as a whole: missing digits, invalid
radix digits, uppercase prefixes and suffixes reject. No floating literals or suffixes
are introduced. Tokens and AST literals retain the original spelling and source span.
All bases denote unsigned mathematical magnitudes, not raw signed bit patterns.
Context and existing i32 defaulting apply; `0xFF` does not fit i8. Directly signed
minima such as `-0x80` in i8 are valid; `-(0x80)` still requires a valid positive i8
operand. Negative unsigned literals reject. Full-width u64 magnitudes are supported.

`left << count` and `left >> count` associate left, below addition and above relational
operators. Each operand may be any supported integer type. The result has the exact
left type; the count is typed independently, defaulting to i32 when unconstrained.
No common operand type is selected. Applicable context may guide an unresolved left
operand, but cannot reopen an established left operation. `<<=`, `>>=`, `>>>`, rotations
and recoverable shift APIs remain unsupported. See [shift semantics](types.md#implemented-shifts-v020).

## Fieldless enum subset (v0.21)

`enum E { A, B, }` and `copy enum E { A, B }` are provisional module declaration
syntax. At least one unique variant is required. `enum` is contextual only in module
declaration position (and after the contextual Copy modifier); existing identifier
uses, including an enum named `enum`, remain valid. `E::A` requires a nominal enum
name and a variant declared by that enum. Qualification is explicit, has two
components; fieldless variants do not admit constructor parentheses or shorthand/imports.

Variant constructions are values, not places: directly borrowing, assigning,
explicitly moving or destroying them is unsupported. Named constants retain their
existing value/place separation. Enums participate in ordinary type annotations,
struct fields, arrays, constants, defaults and immutable statics. Only `==` and `!=`
are supported enum operators; their [inspection semantics](memory.md#implemented-enum-inspection)
are independent of Copy for entirely fieldless enum types. Numeric discriminants, generics, local enums,
custom enum destructors and representation annotations are not parsed or accepted.
The following payload/match subset extends this declaration grammar. These are implementation boundaries, not permanent prohibitions.

## Payload enums and basic matching (v0.22)

Provisional declarations permit mixed alternatives: `enum E { Empty, Data(i32),
Named { value: i32 } }`. Payload lists must be nonempty; positional components are
ordered and named fields unique. Payload defaults, reference components, recursive
by-value types (including zero-length containment), generics and custom enum
destructors remain unsupported. Construct with `E::Data(42)` or
`E::Named { value: 42 }`, supplying every component exactly once. Named initializers
execute in written order with existing contextual typing and lossless widening.

Statements have block arms: `match e { E::Empty => {}, E::Data(n) => { use(n); },
E::Named { value: n } => { use(n); }, }`. Expressions have expression arms:
`match e { E::Empty => 0, E::Data(n) => n, E::Named { value } => value }`.
Commas separate arms; a trailing comma is permitted. Qualification is mandatory.
Named bindings use `field: binding` or shorthand `field`. Ignored immediate
components use `_` or `field: _`; all named components must be mentioned.
Bindings are immutable and arm-scoped. The advanced subset below adds guards,
nested/or/range/literal patterns and explicit payload references; rest patterns
and mutable value bindings remain deferred.
`match` is contextual before a scrutinee/arm list; ordinary identifier and call
uses remain available where unambiguous.

Every basic enum match covers every variant; read-only matches may use a final whole wildcard
`_`. Duplicate variants and arms after a wildcard are errors. Existing places,
including checked runtime-indexed places and dereferenced descriptors, are inspected
read-only. Bindings copy eligible immediate components; ignored components are not
extracted. Fresh ordinary values (including constant materializations) are consumed.
Explicit whole-local/parameter consumption uses `match move local`. Consuming
matches transfer every component; the advanced subset below permits hidden owners
for ignored components. Subobject consumption and escaping payload borrowing remain deferred.

Expression arms produce a compatible owned result, using contextual literal typing
and existing lossless widening to an established/contextual type. No new common
numeric type is invented. Reference-valued results are deferred. Block arms retain
ordinary return/break/continue and cleanup. Required matches support expression arms,
Copy bindings and selective execution, not consuming matches or arbitrary statements.

## Advanced matching and payload borrowing (v0.23)

The provisional grammar extends the basic subset:

```text
pattern = atom ("|" atom)*
atom = "_" | name | "ref" name | "ref" "mut" name
     | integer | integer "..=" integer | "true" | "false" | "()"
     | Enum "::" Variant
     | Enum "::" Variant "(" pattern ("," pattern)* ","? ")"
     | Enum "::" Variant "{" named-patterns "}"
     | Struct "{" named-patterns "}"
     | "[" (pattern ("," pattern)* ","?)? "]"
named-patterns = (field (":" pattern)? ("," field (":" pattern)?)* ","?)?
arm = pattern ("if" expression)? "=>" expression-or-statement-block
```

Named shorthand binds the same field name by value. Struct/named-variant fields
must be complete and unique; arrays require exact length. `ref` is contextual
inside a binding pattern. Signed literal endpoints obey exact representability;
radices and separators retain existing literal rules. Only inclusive ranges with
literal endpoints are supported. Open/exclusive/computed ranges, tuple patterns,
rest patterns, string/char/float patterns and guards on individual alternatives
remain deferred.

`match mut place { ... }` explicitly requests mutable inspection. `ref mut name`
is available only after successful commitment; it implies neither mutable value
bindings nor general temporary borrowing. `ref name` permits tentative shared
guard access. A false guard skips all remaining alternatives of that arm. `unit`
remains the Unit type spelling; `()` remains its value and literal-pattern syntax.
See [the example](../../examples/advanced_matching.cernic).
