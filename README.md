# Cernic

[![CI](https://github.com/cernic-lang/cernic/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/cernic-lang/cernic/actions/workflows/ci.yml?query=branch%3Amain)

Cernic is a general-purpose native language project focused on safety, clarity and predictable performance, with low-level control and C interoperability. Source files use `.cernic`. The Rust compiler checks primitive programs, lowers them through validated typed IR, and uses Cranelift to generate standalone native executables.

Development now proceeds through small working compiler features. Start with the [roadmap](ROADMAP.md) and [contribution workflow](CONTRIBUTING.md).

## Language specification

These subject documents are the authoritative homes of the consolidated accepted semantics. **Accepted** describes a design contract, not an implemented feature. An explicitly **intended**, **provisional** or **deferred** feature retains that qualification. Examples and notation do not fix the grammar. Historical IDs in subject introductions help locate prior rationale; they are not a new administrative scheme.

| Subject | Contents |
|---|---|
| [Types](docs/spec/types.md) | Identity, primitives, text, products, sums and Optional |
| [Compatibility](docs/spec/compatibility.md) | Inference, conversions and approved adaptations |
| [Memory](docs/spec/memory.md) | Ownership, loans, provenance, initialization, sharing and allocation |
| [Execution](docs/spec/execution.md) | Evaluation, reservations, cleanup and replacement |
| [Errors](docs/spec/errors.md) | Recoverable outcomes, panic, completion and foreign failures |
| [Abstraction](docs/spec/abstraction.md) | Generics, interfaces, callables and erasure |
| [Constants](docs/spec/constants.md) | Required evaluation, materialization and static storage |
| [Representation](docs/spec/representation.md) | Independent capabilities, target layout and encodings |
| [Syntax](docs/spec/syntax.md) | Provisional notation and ergonomic questions |

[Open questions](docs/open-questions.md) collects unresolved design work. [Compiler direction](docs/architecture/compiler.md) distinguishes implementation choices from semantics. [Verification](docs/architecture/verification.md) describes the intended independent reference machine and the limits of current evidence.

## Existing implementation

The root Cargo package (v0.16.0) contains the reusable compiler library and the `cernic` executable. Cernic's own implementation forbids unsafe Rust. The native backend uses Cranelift 0.137.1 and, on Windows MSVC, `find-msvc-tools` for toolchain discovery:

```text
cargo build
cargo run -- check examples/hello.cernic
cargo run -- tokens examples/hello.cernic
cargo run -- ast examples/hello.cernic
cargo run -- ir examples/hello.cernic
cargo run -- ir examples/maximum.cernic
cargo run -- check examples/factorial.cernic
cargo run -- ir examples/gcd.cernic
cargo run -- check examples/initialization.cernic
cargo run -- ir examples/ownership.cernic
cargo run -- check examples/destruction.cernic
cargo run -- ir examples/cleanup.cernic
cargo run -- check examples/borrowing.cernic
cargo run -- ir examples/reborrowing.cernic
cargo run -- check examples/borrowed_returns.cernic
cargo run -- ir examples/returned_reborrows.cernic
cargo run -- check examples/field_borrowing.cernic
cargo run -- ir examples/projected_returns.cernic
cargo run -- build examples/hello.cernic
cargo run -- build examples/maximum.cernic -o maximum.exe
cargo run -- build examples/hello.cernic --emit obj
cargo run -- run examples/hello.cernic
cargo run -- --help
cargo run -- --version
```

After building, use `target/debug/cernic` directly (`cernic.exe` on Windows), or install with `cargo install --path .` to run `cernic check examples/hello.cernic`.

The [provisional source subset](docs/spec/syntax.md#implemented-frontend-subset) supports typed functions and direct calls, immutable parameters, `let`/`var` bindings, assignment, explicit returns, integer/Boolean expressions, comments, nested lexical blocks with shadowing, and `if`/`else if`/`else`, `while`, `loop`, `break` and `continue` statements. Loops nest, reevaluate conditions and initialize body-local bindings on each entry. Structural reachability accepts non-completing unconditional loops and checks unreachable source. Every reachable function exit requires an explicit return, including unit functions. Integer defaulting and lossless widening follow the accepted [compatibility rules](docs/spec/compatibility.md); narrowing and unsupported mixed operands are rejected. No `main` function is required for checking.

Explicitly typed locals may defer initialization. `check` enforces initialization and ownership across reachable branches and loops, including immutable initialization once per dynamic binding instance. Finite acyclic nominal structs, including nested structs, are non-Copy by default; `move` explicitly transfers existing owners (including primitives), while construction and function results transfer directly. Primitive field reads preserve the enclosing owner. The `initialization` and `ownership` examples return 42.


Nominal structs may declare `drop Resource(self) { ... }` with a restricted field-reading receiver. `drop resource;` ends a whole value lifetime early. Automatic cleanup follows reverse declaration order on normal scope completion, return, break and continue; owned parameters follow body locals in reverse parameter order. Moves, calls and returns transfer obligations exactly once. Replacement evaluates the new value before destroying the old one, and conditional cleanup uses compiler-generated flags only where occupancy differs across paths. Panic remains abort-only with no unwinding. The `destruction` and `cleanup` examples both return 42; native test-only recording verifies actual destructor execution and ordering.

Shared (`&T`) and exclusive (`&mut T`) references support whole-place borrowing, primitive dereferencing, borrowed function parameters and struct field access/mutation. Shared references copy; exclusive references move or explicitly reborrow with `&mut *parent`. CFG liveness ends loans after their last uses, retains possible origins at joins and keeps ancestors restricted while descendants remain live. Stable native stack storage preserves mutation visibility and destructor payloads without runtime borrow checking. The `borrowing` and `reborrowing` examples return 42. See the [supported subset and conservative limits](docs/spec/memory.md#implemented-static-borrowing-subset).

Concrete functions can return references using a mandatory single-input contract, for example `fn view(value: &i32) -> &i32 from value { return value; }`. Shared returns copy access; exclusive returns require explicit movement of existing descriptors or an explicit reborrow. Each reachable return is checked against the declared origin, and callers retain only that argument's loan and ancestor dependencies. Forward calls, forwarding chains and recursion use declared contracts. Return operands stay live through cleanup; valid outgoing capabilities can survive callee-local descriptor termination. Both `borrowed_returns` and `returned_reborrows` return 42. Native pointers carry no runtime lifetime metadata. See [borrowed-return contracts](docs/spec/memory.md#explicit-borrowed-return-contracts) for the supported boundaries.

Version 0.10 supports forward-declared, finite nested structs, primitive access through complete paths, borrowing intermediate aggregates or leaves, and contracts such as `from scene.rect.origin.x`. Regions use resolved paths: siblings are disjoint, ancestors overlap descendants, and inherited ancestor restrictions remain active. Construction and movement transfer complete ownership. Cleanup runs each custom destructor before recursively destroying fields in reverse declaration order, even when a container has no custom destructor. Nested native layouts preserve child padding and use coherent owner storage; no runtime loan metadata or per-field cleanup flags are added. `nested_aggregates` and `nested_borrowing` both return 42. See [hierarchical borrowing](docs/spec/memory.md#field-sensitive-borrowing) and [implementation limits](docs/architecture/compiler.md#nested-aggregate-representation-and-focused-review).

Version 0.11 adds structural fixed-size arrays (`[T; N]`), contextual initializer lists, constant-index access, mixed field/index borrowing and indexed return contracts. Whole-owner transfers and recursive reverse-index destruction use the existing ownership machinery. Named arrays expose type-derived `u64` `.len`; projected length queries remain deferred. Version 0.12 implements structural array Copy and provisional `copy struct` opt-in: eligible whole values, subobjects and referents can be copied into independent owners. Explicit movement still invalidates the source. See [Copy capabilities](docs/spec/memory.md#implemented-copy-capabilities). The `structural_copy` and `copy_borrowing` examples both return 42. Both `fixed_arrays` and `indexed_borrowing` return 42. Version 0.13 adds bounded required primitive expressions in array lengths, indices and indexed return contracts. For example, `[i32; 2 + 2]` and `values[4 / 2]` resolve before type and loan analysis. The `constant_arrays` and `constant_projections` examples both return 42. See the [constant evaluator boundary](docs/spec/constants.md#implemented-required-evaluation-v013) for typing, checked arithmetic and resource limits. Ordinary runtime arithmetic remains unchanged.

Version 0.14 adds module-level typed primitive `const` declarations, `const_assert(...)`, and non-shift integer `& | ^ ~` operations in required and ordinary expressions. Forward constant references are supported; complete dependency cycles are rejected, including skipped branches. Locals and parameters shadow constants consistently. Bitwise operands require identical established integer types, with contextual literals and separately permitted result widening. The [named constants example](examples/named_constants.cernic) returns 42 and is included in both smoke scripts. See [named constant behavior and limits](docs/spec/constants.md#named-primitive-constants-and-assertions-v014). See the [supported array subset](docs/spec/syntax.md#fixed-size-array-subset-v011) and [implementation notes](docs/architecture/compiler.md#fixed-size-array-representation-and-focused-review).

Version 0.15 adds eligible aggregate constants, nested construction and projections, independent materialization of non-Copy values, the provisional Unit literal `()`, and fixed-array repetition `[value; count]`. Materialization eligibility is separate from Copy and excludes custom destruction recursively, including through zero-length arrays. Repetition requires Copy at every length, evaluates its initializer once for nonzero counts and never for zero. Mixed type/value prerequisites and expanded values/generated construction are bounded. The [aggregate constants example](examples/aggregate_constants.cernic) returns 42 without Copy opt-in and is included in both smoke scripts. See [supported aggregate constants](docs/spec/constants.md#aggregate-constant-materialization-v015) and [syntax](docs/spec/syntax.md#aggregate-constants-unit-and-repetition-v015).

Version 0.16 adds explicit struct field defaults, such as `struct Point { x: i32 = 0, y: i32 = 0 }`. Every default is evaluated once in module context, including unused or overridden declarations. Omitted fields receive fresh values after written initializers; explicit overrides suppress default materialization. Eligibility depends on the field type independently of Copy or an enclosing destructor. Defaults and constants share bounded dependency, evaluation and value accounting. The [aggregate defaults example](examples/aggregate_defaults.cernic) returns 42 and brings both native smoke scripts to twenty-five examples. See [the supported defaults contract](docs/spec/constants.md#explicit-aggregate-defaults-v016).

`src/` separates source handling, diagnostics, lexing, parsing, syntax and semantic checking from CLI handling. Checking retains the AST, resolved identities, scope tree, expression types and widening records. `ir.rs`, `lowering.rs`, `binding_analysis.rs`, `loan_analysis.rs`, `cleanup.rs` and `ir_validation.rs` define, analyze, elaborate and independently validate a small three-address IR. Branches preserve short-circuit evaluation; internal places carry values across blocks. The [compiler notes](docs/architecture/compiler.md#current-typed-ir) describe the representation and validation boundary. `tests/` includes frontend, control-flow, lowering, malformed-IR and CLI tests with actual source fixtures.

The development toolchain is pinned to Rust 1.99.1 with rustfmt and Clippy in `rust-toolchain.toml`, without pinning a host target. The production package declares Rust 1.97 as its minimum supported version; Rust 1.97.0 passed hosted tests on both supported platforms. Keep `Cargo.lock` in Git.

Run the compiler checks from the repository root:

```text
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release --all-targets
cargo +1.97.0 test --locked --all-targets
```

[CI](.github/workflows/ci.yml) runs on pushes to `main`, pull requests targeting `main`, and manual dispatch. Its primary matrix uses Windows Server 2025 x86-64 MSVC and Ubuntu 24.04 x86-64 GNU with Rust 1.99.1: production and separate laboratory formatting, debug/release tests and Clippy, plus standalone native example execution. A separate matrix tests production with Rust 1.97.0 and the committed dependency graph on both hosts. Historical baseline verification: all four jobs passed on `main` at `31a41b5` in hosted run #3 (8 minutes 55 seconds), verifying Windows and Linux native execution and Rust 1.97.0 compatibility. The v0.13 release at `d6cfeb8` passed all four jobs in [hosted run 25](https://github.com/cernic-lang/cernic/actions/runs/49388703615). The v0.14 release at `25137cc` passed all four jobs in [hosted run 27](https://github.com/cernic-lang/cernic/actions/runs/49456665556). The v0.15 release at `b9951a63c2c5f6440cf7144a05d94ed38e2c9241` passed all four jobs in [hosted run 29](https://github.com/cernic-lang/cernic/actions/runs/49693195672). The v0.16 defaults changes still require independent approval and their own hosted run; baseline results do not verify this feature. See [local reproduction and branch workflow](CONTRIBUTING.md).

The frontend stops at the first error. Unreachable source is still checked but is not lowered. General inference, modules, multiple return origins, reference-containing aggregates, partial ownership and general FFI remain future work. Textual IR is a development display, not a stable serialization format.

## Native builds and execution

| Host | Toolchain | Status |
|---|---|---|
| Windows x86-64 MSVC | Visual Studio C++ Build Tools, Windows SDK and MSVC runtime libraries; discovered automatically | Baseline native compilation and execution verified in hosted CI on Windows Server 2025 with Rust 1.99.1 and 1.97.0 |
| Linux x86-64 GNU | GCC/Clang-compatible `cc` driver and system development/startup libraries | Baseline native compilation and execution verified in hosted CI on Ubuntu 24.04 with Rust 1.99.1 and 1.97.0 |

Windows GNU, Linux musl, other architectures/OSes and cross-compilation are rejected by the native commands. Frontend commands remain independent of native target support. Cranelift 0.137.1 requires Rust 1.97 or newer. `CERNIC_LINKER` can specify one linker executable path (no shell command or embedded flags): `link.exe` for MSVC or a GCC/Clang compiler driver on Linux. Nothing installs or modifies system toolchains automatically.

Executable builds require a parameterless `main` returning `i32` or `unit`. `hello` and `maximum` return 42; `factorial` returns 120 and `gcd` returns 21. Unit main returns zero. The default output is the source stem in the current directory, with `.exe` on Windows; `-o` uses the exact supplied path. `--emit obj` writes COFF `.obj` on Windows or ELF `.o` on Linux without linking, without requiring main, and without an entry wrapper. These objects are inspection/development artifacts, not a stable library ABI; ordinary executable builds generate the platform entry wrapper.

`run` builds in a temporary directory, inherits stdin/stdout/stderr, propagates program status, and removes temporary artifacts after completion. An ordinary nonzero return is not a compiler error. Windows preserves the i32 exit bit pattern; Unix-like exit codes expose only the low eight bits. Unix abnormal termination is reported and mapped to 128 + signal. On Windows Cernic panic status and recognized system-exception statuses are reported separately; an explicit source return with identical bits is indistinguishable by exit status alone. When invoked through `cargo run`, Cargo itself labels any nonzero program status as an error; invoking `cernic run` directly avoids that Cargo message.

Arithmetic uses explicit overflow/underflow, zero-divisor and signed-division checks. Panic diagnostics identify the operation and source filename/line/column before abort-only termination: `TerminateProcess` with status `0xE043434E` on Windows, `abort`/SIGABRT on Linux. Reporting is best effort using static strings and a system write call; there is no unwinding, stack trace or cleanup guarantee. Signed MIN % -1 returns zero, while MIN / -1 panics, as specified in [primitive arithmetic](docs/spec/types.md#primitive-arithmetic).

Builds stage artifacts and publish only after successful emission/linking. Failed builds leave prior output unchanged and report failure; output aliases of the input source are rejected. `tests/native.rs` compiles actual source, links and runs programs with bounded execution time, including full-width numeric comparisons and panic checks. On supported hosts missing native toolchains fail these tests with an explicit message, rather than counting unavailable execution as a pass. Unsupported hosts do not run the native test module. Generated executables need system runtime components but not the Cernic compiler.

[cernic-lab](cernic-lab/README.md) contains the unchanged reconciled Rust experiments and executable regression tests. It is a potential source of reference-machine components, not a required production compiler architecture. See [what the experiments establish](docs/architecture/experiments.md).

```text
cd cernic-lab
cargo test --locked --offline --all-targets
```

## Research history

Frozen research baselines are preserved separately in the original development workspace and are not included in this repository. They retain accepted rationale, earlier alternatives, detailed findings, examples and execution evidence. Checkpoint-10 is the final baseline of the former research process. Its sequential investigation gates and checkpoint workflow no longer govern development. Historical text remains historical; use the subject specification and current roadmap for active work.

The project is a personal effort intended for real applications, without a feature-parity requirement, release deadline or premature stability promise. Prefer the simplest viable solution and justify complexity through implementation. Names for tools, packages and ecosystem services remain provisional; their historical availability checks are not current claims.
