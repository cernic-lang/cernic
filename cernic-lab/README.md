# Cernic experimental models

This is the single Rust crate from reconciled LAB-004, preserving its source, executable tests, Cargo configuration/lockfile and helper tool unchanged. It includes semantic identity, representation/layout, abstract provenance and initialization/lifecycle experiments. It is not a source-language compiler or a complete safety oracle.

The [experiment summary](../docs/architecture/experiments.md) explains useful components, established evidence and limitations. The [verification direction](../docs/architecture/verification.md) describes possible independent reference-machine reuse. The production compiler need not adopt these internal structures.

## Run

Rust 2021, safe Rust, no external dependencies. The delivered code uses recent stable Rust APIs; the recorded toolchain was Rust/Cargo 1.99.1. No lower minimum Rust version has been established.

```text
cargo fmt --all -- --check
cargo test --locked --offline --all-targets
cargo test --locked --offline --release --all-targets
cargo clippy --all-targets -- -D warnings
```

Run from this directory. Use named tests or `cargo test --test initialization_corrective` for focused work. The legacy helper under `tools/` remains unchanged and optional; its detailed output is not a new workflow requirement. Keep any generated logs outside the active documentation tree.

Historical reports, failed reproductions, coverage classifications and earlier source snapshots are recoverable from the frozen original archives preserved separately in the original development workspace, outside this repository. The root [specification index](../README.md#specifications) is authoritative for language semantics, including the distinction between experimental state and native runtime requirements.

## License

Original laboratory source, tests, tools and technical documentation are available under [MIT](LICENSE-MIT) OR [Apache 2.0](LICENSE-APACHE), at the recipient's choice. See [COPYRIGHT](COPYRIGHT) and the root repository's [contributor guidelines](../CONTRIBUTING.md#contribution-licensing-and-certification) and [licensing policy](../docs/governance/licensing-policy.md). The local license and copyright files mirror the root files so future standalone package artifacts include the applicable terms; keep these copies synchronized. This licensing metadata does not change the historical experimental behavior or semantic authority of the laboratory.
