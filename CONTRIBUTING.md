# Development workflow

Start with a concrete implementation objective and a small usable slice. Discuss a genuinely unresolved architectural question when it blocks that objective; otherwise implement, test actual behavior, update the relevant specification, commit, and continue.

## Make a change

1. Identify the behavior to add or correct and its authoritative subject document.
2. Resolve semantic uncertainty explicitly. Record unresolved alternatives in [open questions](docs/open-questions.md) or an issue; do not let existing experimental code silently decide language semantics.
3. Implement the smallest coherent slice. Preserve operator changes and avoid unrelated refactoring.
4. Add named executable tests for positive, negative, boundary and interaction behavior where relevant. An ordinary defect normally needs a regression test and a fix, not a new finding/reconciliation document.
5. Update the rule in its existing home. Link to that rule from other documents instead of restating it. Mark provisional grammar, implementation choices and unsupported capabilities clearly.
6. Review the diff, run relevant checks, and commit with a concrete explanation of behavior and validation. Never rewrite shared history to erase failed approaches or accepted decisions.

Use an ADR only for a significant decision whose alternatives and rationale deserve durable explanation. Create it when needed; there is no empty ADR catalog or new required numbering series. Source revisions and test names provide routine traceability.

## Current Rust checks

The root `rust-toolchain.toml` pins development to Rust 1.99.1 with rustfmt and Clippy on the host platform. The production dependency minimum is Rust 1.97, as documented in the README; this lower toolchain has not been independently verified. Retain `Cargo.lock` and use locked dependency resolution for validation.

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

## Keep the process small

Use Git for working history. There are no mandatory ZIP checkpoints, nested archive chains, per-change SHA manifests, acceptance matrices, new administrative IDs or mandatory reconciliation reports. Do not copy execution logs into several documentation trees. Preserve a failure when it explains a decision or regression; keep routine CI output with its run.

Frozen research is preserved separately in the original development workspace, outside this repository and separate from active semantics. Do not amend it. For a future semantic amendment, change the authoritative subject document deliberately, explain the reason in the commit/ADR when warranted, and retain a test demonstrating the resulting behavior. Significant unresolved semantic changes still require discussion.
