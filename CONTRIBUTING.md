# Development workflow

Start with a concrete implementation objective and a small usable slice. Discuss a genuinely unresolved architectural question when it blocks that objective; otherwise implement, test actual behavior, update the relevant specification, commit, and continue.

## Contribution licensing and certification

Original Cernic software, tools, laboratory material, examples, tests and technical documentation are offered under [MIT](LICENSE-MIT) OR [Apache 2.0](LICENSE-APACHE), at the recipient's choice. Contributions to that material must be available under **both** licenses. Contributions to the explicitly designated [language specification](docs/spec/LICENSE.md) are submitted under CC BY 4.0; reusable source examples there follow the dual software licensing terms. See the [licensing policy](docs/governance/licensing-policy.md) for exact boundaries.

Contributors must have the necessary rights to submit under the applicable licenses. Disclose externally sourced material, its provenance and licensing terms, and preserve relevant copyright, license and attribution notices. Separately licensed material needs explicit identification and operator approval before inclusion. Do not submit material you lack rights to distribute. Contributors retain copyright; no copyright assignment or Contributor License Agreement is required.

### Developer Certificate of Origin

New contributions must carry a sign-off certifying the [Developer Certificate of Origin 1.1](DCO). Read the certificate before adding your sign-off:

```text
git commit -s -m "Describe contribution"
```

Git adds a `Signed-off-by: Name <email>` trailer using your configured identity. Use your own accurate identity and sign off only when you can make the certification, including any employer or third-party rights involved. DCO sign-off is a contributor certification, distinct from cryptographic commit signing (`git commit -S`); one does not substitute for the other.

This requirement is prospective. Historical commits need no retroactive sign-off and shared history must not be rewritten for this adoption. No mandatory CI enforcement or GitHub app is introduced. The [future DCO recommendation](docs/governance/dco-enforcement.md) describes activation choices requiring operator approval.

The existing development workflow below continues to govern architectural decisions, specification changes, compiler work, regressions, laboratory experiments, formatting, strict Clippy, MSRV, documentation and review. Licensing does not relax those requirements or authorize a commit, merge or release without the applicable approval.

## Make a change

1. Identify the behavior to add or correct and its authoritative subject document.
2. Resolve semantic uncertainty explicitly. Record unresolved alternatives in [open questions](docs/open-questions.md) or an issue; do not let existing experimental code silently decide language semantics.
3. Create a short-lived feature branch from synchronized `main` and implement the smallest coherent slice. Preserve operator changes and avoid unrelated refactoring.
4. Add named executable tests for positive, negative, boundary and interaction behavior where relevant. An ordinary defect normally needs a regression test and a fix, not a new finding/reconciliation document.
5. Update the rule in its existing home. Link to that rule from other documents instead of restating it. Mark provisional grammar, implementation choices and unsupported capabilities clearly.
6. Review the diff, run relevant checks, and commit with a concrete explanation of behavior and validation. Open a pull request targeting `main` and review the CI results before merging. Never rewrite shared history to erase failed approaches or accepted decisions.

Use an ADR only for a significant decision whose alternatives and rationale deserve durable explanation. Create it when needed; there is no empty ADR catalog or new required numbering series. Source revisions and test names provide routine traceability.

## Current Rust checks

The root `rust-toolchain.toml` pins development to Rust 1.99.1 with rustfmt and Clippy on the host platform. The production package declares Rust 1.97 as its minimum; hosted CI verified Rust 1.97.0 on Windows x86-64 MSVC and Linux x86-64 GNU. Retain `Cargo.lock` and use locked dependency resolution for validation.

Run from the repository root for the production compiler:

```text
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release --all-targets
```

Run separately from `cernic-lab` when changing the laboratory:

```text
cargo fmt --all -- --check
cargo test --locked --offline --all-targets
cargo test --locked --offline --release --all-targets
cargo clippy --locked --all-targets -- -D warnings
```

Use checks appropriate to a documentation-only change: review semantic preservation and internal links; do not add mirrored tests for prose. Report commands actually run and meaningful limitations. Keep generated build output out of Git. The production checks exercise the implemented source subset; the laboratory commands are not proof of source-language conformance.

## Continuous integration

The [CI workflow](.github/workflows/ci.yml) uses `windows-2025` (x86-64 MSVC) and `ubuntu-24.04` (x86-64 GNU). `Primary / <platform>` checks production and the separate laboratory with Rust 1.99.1, including debug/release native regressions. `Rust 1.97.0 / <platform>` independently tests production and its locked dependencies without duplicating formatting or Clippy. All four jobs passed in hosted run #3 on `main` at `31a41b5`, including native execution on both platforms and minimum-version compatibility.

Each job installs its exact host toolchain with rustup and sets `RUSTUP_TOOLCHAIN`, overriding the development pin. It checks the Rust release/host and native linker prerequisites. Supported native tests fail on missing linkers; they are not skipped. Linux timed-out test processes use a separate process group so cleanup also kills generated descendants; Windows uses `taskkill /T /F`. The Linux descendant cleanup regression passed in that hosted run.

Reproduce primary checks using the commands above on either supported host, with MSVC C++ tools and Windows SDK or Linux `cc` and development/startup libraries installed. To reproduce the minimum check from the root:

```text
rustup toolchain install 1.97.0 --profile minimal
rustc +1.97.0 -vV
cargo +1.97.0 --version
cargo +1.97.0 test --locked --all-targets
```

Do not regenerate lockfiles or change the documented minimum to hide failures. Minimum-version discrepancies require operator review.

The primary smoke scripts build the compiler, check `cernic 0.19.0`, compile all twenty-eight examples into temporary directories and directly execute each output. Factorial returns 120, gcd returns 21, and the others (including destruction, cleanup, borrowing, reborrowing borrowed returns, field borrowing and projected returns) return 42. Native destructor trace tests run through the existing production debug/release and MSRV jobs; instrumentation is unavailable in production compiler commands. To run the same Windows smoke check in PowerShell:

```powershell
$env:RUSTUP_TOOLCHAIN = '1.99.1-x86_64-pc-windows-msvc'
$env:CI_RUST_TARGET = 'x86_64-pc-windows-msvc'
$env:CARGO_BUILD_TARGET = $env:CI_RUST_TARGET
./.github/scripts/smoke-windows.ps1
```

On Linux, use Bash:

```bash
export RUSTUP_TOOLCHAIN=1.99.1-x86_64-unknown-linux-gnu
export CI_RUST_TARGET=x86_64-unknown-linux-gnu
export CARGO_BUILD_TARGET="$CI_RUST_TARGET"
bash .github/scripts/smoke-linux.sh
```

CI uses only SHA-pinned GitHub-owned checkout with credential persistence disabled and `contents: read`. It requires no secrets or external actions. Four jobs run per invocation, without caching or artifact uploads, with 30-minute primary and 20-minute minimum-version limits; superseded runs are canceled and matrix failures do not cancel the other platform. Successful run #3 completed in 8 minutes 55 seconds. Pushes to feature branches alone do not trigger CI; open a pull request, or dispatch manually. Do not weaken Actions policy if a run is blocked.

## Keep the process small

Use Git for working history. There are no mandatory ZIP checkpoints, nested archive chains, per-change SHA manifests, acceptance matrices, new administrative IDs or mandatory reconciliation reports. Do not copy execution logs into several documentation trees. Preserve a failure when it explains a decision or regression; keep routine CI output with its run.

Frozen research is preserved separately in the original development workspace, outside this repository and separate from active semantics. Do not amend it. For a future semantic amendment, change the authoritative subject document deliberately, explain the reason in the commit/ADR when warranted, and retain a test demonstrating the resulting behavior. Significant unresolved semantic changes still require discussion.


For v0.16 defaults, `tests/aggregate_defaults.rs` covers declaration-context resolution,
precise default prerequisites, cached values, checked construction plans, ownership,
resource boundaries and real compiler-executable nesting tests. Native destructor
traces in `src/destruction_tests.rs` compare explicit and defaulted constructions.
These run in the existing debug, release and MSRV test commands. The smoke scripts
also execute `aggregate_defaults`; `check`, `tokens`, `ast` and `ir` coverage for it
is persistent in the integration tests. Local verification is separate from the
independent approval review and hosted CI release gates.

## Native compiler commands

| Host | Toolchain | Status |
|---|---|---|
| Windows x86-64 MSVC | Visual Studio C++ Build Tools, Windows SDK and MSVC runtime libraries; discovered automatically | Baseline native compilation and execution verified in hosted CI on Windows Server 2025 with Rust 1.99.1 and 1.97.0 |
| Linux x86-64 GNU | GCC/Clang-compatible `cc` driver and system development/startup libraries | Baseline native compilation and execution verified in hosted CI on Ubuntu 24.04 with Rust 1.99.1 and 1.97.0 |

Windows GNU, Linux musl, other architectures/OSes and cross-compilation are rejected by the native commands. Frontend commands remain independent of native target support. Cranelift 0.137.1 requires Rust 1.97 or newer. `CERNIC_LINKER` can specify one linker executable path (no shell command or embedded flags): `link.exe` for MSVC or a GCC/Clang compiler driver on Linux. Nothing installs or modifies system toolchains automatically.

Executable builds require a parameterless `main` returning `i32` or `unit`. `hello` and `maximum` return 42; `factorial` returns 120 and `gcd` returns 21. Unit main returns zero. The default output is the source stem in the current directory, with `.exe` on Windows; `-o` uses the exact supplied path. `--emit obj` writes COFF `.obj` on Windows or ELF `.o` on Linux without linking, without requiring main, and without an entry wrapper. These objects are inspection/development artifacts, not a stable library ABI; ordinary executable builds generate the platform entry wrapper.

`run` builds in a temporary directory, inherits stdin/stdout/stderr, propagates program status, and removes temporary artifacts after completion. An ordinary nonzero return is not a compiler error. Windows preserves the i32 exit bit pattern; Unix-like exit codes expose only the low eight bits. Unix abnormal termination is reported and mapped to 128 + signal. On Windows Cernic panic status and recognized system-exception statuses are reported separately; an explicit source return with identical bits is indistinguishable by exit status alone. When invoked through `cargo run`, Cargo itself labels any nonzero program status as an error; invoking `cernic run` directly avoids that Cargo message.

Arithmetic uses explicit overflow/underflow, zero-divisor and signed-division checks. Panic diagnostics identify the operation and source filename/line/column before abort-only termination: `TerminateProcess` with status `0xE043434E` on Windows, `abort`/SIGABRT on Linux. Reporting is best effort using static strings and a system write call; there is no unwinding, stack trace or cleanup guarantee. Signed MIN % -1 returns zero, while MIN / -1 panics, as specified in [primitive arithmetic](docs/spec/types.md#primitive-arithmetic).

Builds stage artifacts and publish only after successful emission/linking. Failed builds leave prior output unchanged and report failure; output aliases of the input source are rejected. `tests/native.rs` compiles actual source, links and runs programs with bounded execution time, including full-width numeric comparisons and panic checks. On supported hosts missing native toolchains fail these tests with an explicit message, rather than counting unavailable execution as a pass. Unsupported hosts do not run the native test module. Generated executables need system runtime components but not the Cernic compiler.


For immutable statics, `tests/immutable_statics.rs`, `tests/static_ir.rs` and
`tests/static_native.rs` cover source behavior, malformed module data, executable
nesting and resource boundaries, and actual object data/relocations/permissions.
The smoke scripts include `immutable_statics`, returning 42. Native destructor trace
coverage includes static returns across local cleanup and cleanup panic. No new
verification dependencies, toolchains or CI jobs are required.


## README scope

Keep the README a concise project introduction: purpose, current capabilities, maturity,
setup, commands and documentation links. A current version and CI badge are appropriate.
Put release-specific review dispositions and verification results in implementation reports,
pull requests and CI records, not temporary approval notes in the README. Keep the roadmap
focused on implementation direction rather than approval checklists; use Git releases and
tags for release history.

Runtime-indexing changes should exercise real debug/release/MSRV compiler executables,
full-width bounds failures, observable evaluation order, stable protected destinations,
coherent owner storage and malformed checked-access IR. Run the existing cleanup and
stack regressions as well as `tests/runtime_indexing*.rs` and the native trace tests.
