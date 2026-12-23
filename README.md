# Cernic

[![CI](https://github.com/cernic-lang/cernic/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/cernic-lang/cernic/actions/workflows/ci.yml?query=branch%3Amain)

Cernic is an experimental systems programming language with a native compiler written in Rust. It explores how safety, performance, readability, portability and low-level control can fit together in a practical language.

The compiler translates `.cernic` source into standalone executables using Cranelift. It checks a growing language subset; it is not complete or production-ready.

## Design goals

- Make ownership, borrowing and resource transfer understandable in source code.
- Manage resources deterministically, without requiring a tracing garbage collector.
- Check access permissions and lifetimes before execution, without runtime loan tables.
- Preserve explicit control over representation and native execution as the language grows.

C interoperability and broader targets are long-term goals. The [specifications](#specifications) distinguish accepted design contracts from implemented capabilities.

## Example

Explicit field defaults keep construction concise. An immutable static gives a value persistent storage that can be shared through references.

```cernic
struct Settings {
    answer: i32 = 42,
}

static SETTINGS: Settings = Settings {};

fn main() -> i32 {
    let settings: &Settings = &SETTINGS;
    return settings.answer;
}
```

This program returns 42. See [examples](examples/) for functions, borrowing, cleanup, arrays and compile-time evaluation, including [immutable statics](examples/immutable_statics.cernic).

## Getting started

Use Rust **1.99.1**, selected by `rust-toolchain.toml`; the minimum supported Rust version is **1.97.0**. Keep the committed lockfile.

Native builds support:

- **Windows x86-64 MSVC:** Visual Studio C++ Build Tools and the Windows SDK.
- **Linux x86-64 GNU:** a GCC/Clang-compatible `cc` driver and system development/startup libraries.

From the repository root:

```text
cargo build --locked
cargo run --locked -- check examples/hello.cernic
cargo run --locked -- run examples/hello.cernic
```

`hello` returns 42, so its nonzero status is expected. Cargo labels a nonzero program status as an error; you can also invoke `target/debug/cernic` directly (`cernic.exe` on Windows).

For linker selection, output paths, object files and platform exit-status details, see [native compiler commands](CONTRIBUTING.md#native-compiler-commands). No command installs native toolchains automatically.

## Compiler commands

| Command | Purpose |
|---|---|
| `cernic check file.cernic` | Check syntax, types, ownership and borrowing |
| `cernic tokens file.cernic` | Display tokens |
| `cernic ast file.cernic` | Display parsed syntax |
| `cernic ir file.cernic` | Display independently validated typed IR |
| `cernic build file.cernic -o output` | Build a native executable |
| `cernic build file.cernic --emit obj` | Emit a native object without linking |
| `cernic run file.cernic` | Build temporarily and execute |
| `cernic --help` / `cernic --version` | Show usage or version |

Executable builds require a parameterless `main` returning `i32` or `unit`. Checking and object emission do not require `main`. Textual AST/IR output is a development aid, not a stable interchange format.

## Current capabilities

- **Types and control flow:** 8/16/32/64-bit signed and unsigned integers, explicit checked/wrapping/saturating conversions, checked-count bitwise shifts, decimal/hex/binary/octal literals with separators, Booleans, Unit, typed functions, direct calls, branches, loops and short-circuit expressions.
- **Ownership and borrowing:** explicit movement, verified structural Copy, shared and exclusive references, field/index-sensitive loans and exact borrowed-return contracts.
- **Resource management:** custom destructors, deterministic scope cleanup and checked replacement; panic is abort-only.
- **Aggregates:** nested nominal structs, fixed arrays, explicit field defaults, Copy-based repetition and bounds-checked runtime indexing.
- **Enums:** nominal fieldless and payload variants, explicit Copy opt-in, nested structural patterns, ranges, alternatives, guards, consuming decomposition and arm-scoped payload references; see [advanced matching](examples/advanced_matching.cernic).
- **Compile-time values:** bounded required evaluation, named constants, aggregate projections, assertions and fresh materialization of eligible non-Copy values.
- **Immutable statics:** required initialization, persistent storage, shared borrowing and exact static-origin reference returns.
- **Native execution:** standalone Windows/Linux executables and relocatable objects through Cranelift.

The [supported syntax](docs/spec/syntax.md#implemented-frontend-subset) and [compiler architecture](docs/architecture/compiler.md) describe the boundaries. Accepted language semantics extend beyond this subset.

## Project status

**Current compiler version: v0.23.0.** Cernic is experimental and actively developed. Syntax and compiler interfaces may change.

The [roadmap](ROADMAP.md) records priorities, [open questions](docs/open-questions.md) records unresolved design work, and [GitHub releases](https://github.com/cernic-lang/cernic/releases) preserve release history. Cernic's own implementation forbids unsafe Rust; this is not a general proof of language or dependency safety.

## Specifications

These documents are the authoritative homes of accepted semantics. “Accepted” does not mean “implemented”; intended, provisional and deferred features retain those qualifications.

| Subject | Documentation |
|---|---|
| Types and expressions | [Types](docs/spec/types.md), [compatibility](docs/spec/compatibility.md), [syntax](docs/spec/syntax.md) |
| Ownership and execution | [Memory](docs/spec/memory.md), [execution](docs/spec/execution.md), [errors](docs/spec/errors.md) |
| Abstraction and data | [Abstraction](docs/spec/abstraction.md), [constants and statics](docs/spec/constants.md), [representation](docs/spec/representation.md) |
| Engineering | [Compiler architecture](docs/architecture/compiler.md), [verification](docs/architecture/verification.md) |

The separate [laboratory](cernic-lab/README.md) preserves executable model experiments. It is a potential source of independent verification components, not a complete execution oracle or a required compiler architecture.

## Contributing

Start with the [development workflow](CONTRIBUTING.md). It covers focused changes, locked builds, formatting, strict Clippy, debug/release tests and MSRV verification. Preserve accepted contracts and add executable evidence for new behavior.

## License

Original Cernic software and technical documentation are dual-licensed under [MIT](LICENSE-MIT) OR [Apache 2.0](LICENSE-APACHE): recipients may choose either license. Commercial and noncommercial use, including proprietary forks, is permitted under the applicable terms. The formally designated [language specification](docs/spec/LICENSE.md) uses CC BY 4.0, with reusable source examples separately available under the software licenses.

Writing or compiling a program with Cernic does not, by itself, impose Cernic's licenses on it. Users may choose their own program licenses; incorporated third-party code, distributed runtime/standard-library components and generated output containing copyrightable licensed material may carry obligations.

See [COPYRIGHT](COPYRIGHT), the separate [trademark policy](TRADEMARKS.md), [contributor licensing and DCO sign-off](CONTRIBUTING.md#contribution-licensing-and-certification), and the [licensing and governance policy](docs/governance/licensing-policy.md). The [dependency inventory](docs/governance/dependency-licenses.md) and [third-party notices](THIRD-PARTY-NOTICES.md) describe upstream terms and audit limitations.
