# Dependency licensing inventory

Audit baseline: `a3b83660a4c4daaccddad298af452e3e5098fed9` (`v0.17.0`), 2026-12-16.
This is an initial source and metadata audit, not a legal determination or a binary bill of materials.

## Scope and method

The repository has two independent Cargo packages, not a shared workspace: `cernic` 0.17.0 and `cernic-lab` 0.1.0. The production lockfile resolves 49 external packages; the laboratory has no external dependencies. There are six direct production dependencies, including Windows/MSVC-only `find-msvc-tools`. Neither package declares development, build or optional dependencies directly. Transitive build dependencies, enabled optional dependencies and target-specific dependencies are included below. Root `--all-features` resolution is identical to default resolution. Unselected optional features and dependencies used only to develop upstream crates are not Cernic dependencies and were not resolved separately.

Evidence: both Cargo manifests and lockfiles; `cargo metadata --locked --offline --format-version 1` for each manifest; production metadata with `--all-features` and with `--filter-platform x86_64-pc-windows-msvc` / `--filter-platform x86_64-unknown-linux-gnu`; resolved dependency edges; locally cached dependency manifests and license/notice files. No dependency or audit tool was installed. The declared expressions below are preserved exactly, including legacy invalid syntax.

Windows resolves 42 external packages and Linux 41. The all-target graph also contains `libc` for RISC-V, `mach2` for macOS/AArch64, and five procedural-macro packages reachable only through `serde_core`'s `cfg(any())` edge (always false). These are inventoried without claiming they are linked into supported Cernic binaries. Build-only dependencies run on the build host; their generated output still needs review for copied material. Normal-path dependencies are potentially incorporated into compiler binaries, not automatically into programs compiled by Cernic. This classification is conservative and does not inspect machine-code elimination.

## Obligations key

| Key | Relevant obligations and compatibility considerations |
|---|---|
| M/A | MIT or Apache 2.0 choice: preserve MIT copyright/permission notices if choosing MIT; if choosing Apache, provide its text, preserve relevant source notices, mark modifications and carry applicable upstream NOTICE attribution. |
| A/LLVM | Apache 2.0 with LLVM exception: retain the Apache terms and exception. The exception has a specific compiler-output allowance and GPLv2 combination provision; it is not a blanket waiver for distributing the compiler. These components are not relicensed MIT by Cernic's choice of license. |
| Z | Zlib: do not misrepresent origin, mark altered source, and preserve the notice in source distributions. |
| M | MIT: retain applicable copyright and permission notices; inspect additional source-level notices. |
| U+M/A | In addition to the MIT/Apache choice, Unicode-3.0 applies; preserve the Unicode copyright and permission notice. |
| B/M/A | BSD-2-Clause, MIT or Apache choice; BSD requires its notice, conditions and disclaimer in source and binary redistribution materials. |
| U/M | Unlicense or MIT choice; MIT notice obligations apply when selecting MIT. |

No obvious incompatible copyleft requirement was identified in the resolved graph. This does not establish ownership, patent clearance, or complete compliance for any particular distribution. Upstream terms remain independent of Cernic's own licenses. The [third-party notices](../../THIRD-PARTY-NOTICES.md) preserve available selected license texts and attribution; an inventory alone is not sufficient redistribution compliance.

## Resolved packages

“W/L” means supported Windows/Linux hosts. “Both” means normal and build paths. Package links identify the exact registry version. Local text names refer to the upstream crate contents, not files in this repository.

| Package | Version | Declared SPDX expression | Classification | Obligations | Local texts / concerns |
|---|---|---|---|---|---|
| [allocator-api2](https://crates.io/crates/allocator-api2/0.2.22) | 0.2.22 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [anyhow](https://crates.io/crates/anyhow/1.0.105) | 1.0.105 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [arbitrary](https://crates.io/crates/arbitrary/1.5.0) | 1.5.0 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [bumpalo](https://crates.io/crates/bumpalo/3.20.4) | 3.20.4 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [cfg-if](https://crates.io/crates/cfg-if/1.0.5) | 1.0.5 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [cranelift-assembler-x64](https://crates.io/crates/cranelift-assembler-x64/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | **Missing packaged license text** |
| [cranelift-assembler-x64-meta](https://crates.io/crates/cranelift-assembler-x64-meta/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; build-only; W/L | A/LLVM | **Missing packaged license text** |
| [cranelift-bforest](https://crates.io/crates/cranelift-bforest/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-bitset](https://crates.io/crates/cranelift-bitset/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | **Missing packaged license text** |
| [cranelift-codegen](https://crates.io/crates/cranelift-codegen/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | direct; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-codegen-meta](https://crates.io/crates/cranelift-codegen-meta/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; build-only; W/L | A/LLVM | `LICENSE` |
| [cranelift-codegen-shared](https://crates.io/crates/cranelift-codegen-shared/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; both normal/build; W/L | A/LLVM | `LICENSE` |
| [cranelift-control](https://crates.io/crates/cranelift-control/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-entity](https://crates.io/crates/cranelift-entity/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-frontend](https://crates.io/crates/cranelift-frontend/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | direct; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-isle](https://crates.io/crates/cranelift-isle/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | transitive; build-only; W/L | A/LLVM | **Missing packaged license text** |
| [cranelift-module](https://crates.io/crates/cranelift-module/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | direct; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-native](https://crates.io/crates/cranelift-native/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | direct; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-object](https://crates.io/crates/cranelift-object/0.137.1) | 0.137.1 | `Apache-2.0 WITH LLVM-exception` | direct; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [cranelift-srcgen](https://crates.io/crates/cranelift-srcgen/0.137.4) | 0.137.4 | `Apache-2.0 WITH LLVM-exception` | transitive; build-only; W/L | A/LLVM | **Missing packaged license text** |
| [crc32fast](https://crates.io/crates/crc32fast/1.5.6) | 1.5.6 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [equivalent](https://crates.io/crates/equivalent/1.0.3) | 1.0.3 | `Apache-2.0 OR MIT` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [find-msvc-tools](https://crates.io/crates/find-msvc-tools/0.1.18) | 0.1.18 | `MIT OR Apache-2.0` | direct; normal / potentially distributed; windows; `cfg(all(windows, target_env = "msvc"))` | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [fnv](https://crates.io/crates/fnv/1.0.7) | 1.0.7 | `Apache-2.0 / MIT` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT`; legacy slash is not valid SPDX; two local texts support MIT OR Apache-2.0 interpretation |
| [foldhash](https://crates.io/crates/foldhash/0.2.0) | 0.2.0 | `Zlib` | transitive; normal / potentially distributed; W/L | Z | `LICENSE` |
| [gimli](https://crates.io/crates/gimli/0.33.0) | 0.33.0 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [hashbrown](https://crates.io/crates/hashbrown/0.16.1) | 0.16.1 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [hashbrown](https://crates.io/crates/hashbrown/0.17.2) | 0.17.2 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [heck](https://crates.io/crates/heck/0.5.0) | 0.5.0 | `MIT OR Apache-2.0` | transitive; build-only; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [indexmap](https://crates.io/crates/indexmap/2.15.0) | 2.15.0 | `Apache-2.0 OR MIT` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [libc](https://crates.io/crates/libc/0.2.191) | 0.2.191 | `MIT OR Apache-2.0` | transitive; unselected on W/L; target-only; `cfg(target_arch = "riscv64")` | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [libm](https://crates.io/crates/libm/0.2.16) | 0.2.16 | `MIT` | transitive; normal / potentially distributed; W/L | M | `LICENSE.txt`; musl/CORE-MATH and per-file notices; package outbound license is MIT, not inferred from contributor terms |
| [log](https://crates.io/crates/log/0.4.35) | 0.4.35 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [mach2](https://crates.io/crates/mach2/0.6.0) | 0.6.0 | `BSD-2-Clause OR MIT OR Apache-2.0` | transitive; unselected on W/L; target-only; `cfg(all(target_arch = "aarch64", target_os = "macos"))` | B/M/A | `LICENSE-APACHE`, `LICENSE-BSD`, `LICENSE-MIT` |
| [memchr](https://crates.io/crates/memchr/2.8.4) | 2.8.4 | `Unlicense OR MIT` | transitive; normal / potentially distributed; W/L | U/M | `COPYING`, `LICENSE-MIT`, `UNLICENSE` |
| [object](https://crates.io/crates/object/0.40.0) | 0.40.0 | `Apache-2.0 OR MIT` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [proc-macro2](https://crates.io/crates/proc-macro2/1.0.107) | 1.0.107 | `MIT OR Apache-2.0` | transitive; unselected on W/L; cfg(any()) / proc-macro chain | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [quote](https://crates.io/crates/quote/1.0.47) | 1.0.47 | `MIT OR Apache-2.0` | transitive; unselected on W/L; cfg(any()) / proc-macro chain | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [regalloc2](https://crates.io/crates/regalloc2/0.15.4) | 0.15.4 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [rustc-hash](https://crates.io/crates/rustc-hash/2.1.4) | 2.1.4 | `Apache-2.0 OR MIT` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [serde](https://crates.io/crates/serde/1.0.230) | 1.0.230 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [serde_core](https://crates.io/crates/serde_core/1.0.230) | 1.0.230 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [serde_derive](https://crates.io/crates/serde_derive/1.0.230) | 1.0.230 | `MIT OR Apache-2.0` | transitive; unselected on W/L; cfg(any()) / proc-macro chain; `cfg(any())` | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [smallvec](https://crates.io/crates/smallvec/1.16.6) | 1.16.6 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [stable_deref_trait](https://crates.io/crates/stable_deref_trait/1.2.1) | 1.2.1 | `MIT OR Apache-2.0` | transitive; normal / potentially distributed; W/L | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [syn](https://crates.io/crates/syn/3.0.10) | 3.0.10 | `MIT OR Apache-2.0` | transitive; unselected on W/L; cfg(any()) / proc-macro chain | M/A | `LICENSE-APACHE`, `LICENSE-MIT` |
| [target-lexicon](https://crates.io/crates/target-lexicon/0.13.6) | 0.13.6 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | `LICENSE` |
| [unicode-ident](https://crates.io/crates/unicode-ident/1.0.27) | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | transitive; unselected on W/L; cfg(any()) / proc-macro chain | U+M/A | `LICENSE-APACHE`, `LICENSE-MIT`, `LICENSE-UNICODE`; Unicode-3.0 is additional, not an alternative |
| [wasmtime-internal-core](https://crates.io/crates/wasmtime-internal-core/50.0.1) | 50.0.1 | `Apache-2.0 WITH LLVM-exception` | transitive; normal / potentially distributed; W/L | A/LLVM | **Missing packaged license text** |

## Unresolved and distribution-specific review

- No dependency lacks a declared license string. `fnv` 1.0.7 uses the legacy `Apache-2.0 / MIT` string; preserve that audit fact rather than editing upstream metadata.
- Six packages omit a local license text: cranelift-assembler-x64 0.137.4, cranelift-assembler-x64-meta 0.137.4, cranelift-bitset 0.137.1, cranelift-isle 0.137.1, cranelift-srcgen 0.137.4, wasmtime-internal-core 50.0.1. Their manifests declare `Apache-2.0 WITH LLVM-exception`. Cached sibling Cranelift packages supply that text. For the 0.137.1 / 50.0.1 packages, their `.cargo_vcs_info.json` identifies Wasmtime revision `c307ec81de02852d815e9849f7c89d955c03c30d`; its [upstream root license](https://raw.githubusercontent.com/bytecodealliance/wasmtime/c307ec81de02852d815e9849f7c89d955c03c30d/LICENSE) was verified. The 0.137.4 packages identify revision `b8fda1ac3663af015d430147be1c70ca56a664c1`; the remote text was unavailable during this audit, although sibling 0.137.4 crates provide the same license. Confirm each omitted-text package's complete upstream attribution before a binary or vendored-source distribution; no contrary license was found.
- `libm` includes permissively licensed musl and CORE-MATH material with individual copyright notices. The notice collection preserves its package license and source-file attribution blocks; recheck actual included code for each distribution.
- No upstream file named NOTICE was found among cached resolved packages. This is not a claim that every upstream repository or future package has no NOTICE requirement.
- Rust standard-library/toolchain components, native MSVC/Windows SDK or Linux runtime components, and GitHub-hosted build infrastructure are outside Cargo.lock. Their distribution obligations require artifact-specific review. CI uses GitHub-owned `actions/checkout` at commit `3d3c42e5aac5ba805825da76410c181273ba90b1` (v7.0.1), which is build infrastructure, not vendored project code.
- No vendored source, submodules, external image/font assets, or external-document imports with explicit third-party attribution were found in tracked project files. The laboratory and subject documents came from an earlier project workspace; Git alone does not prove authority over that material. The ownership finding and operator confirmation belong in the [implementation report](licensing-report.md).

This snapshot must be revisited when dependencies, targets, features, packaging or runtime embedding change. It introduces no automated compliance gate and makes no claim that all obligations have been discharged.
