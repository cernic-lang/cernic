# Development workflow

Start with a concrete implementation objective and a small usable slice. Discuss a genuinely unresolved architectural question when it blocks that objective; otherwise implement, test actual behavior, update the relevant specification, commit, and continue.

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

The primary smoke scripts build the compiler, check `cernic 0.16.0`, compile all twenty-five examples into temporary directories and directly execute each output. Factorial returns 120, gcd returns 21, and the others (including destruction, cleanup, borrowing, reborrowing borrowed returns, field borrowing and projected returns) return 42. Native destructor trace tests run through the existing production debug/release and MSRV jobs; instrumentation is unavailable in production compiler commands. To run the same Windows smoke check in PowerShell:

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
