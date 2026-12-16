# Licensing and governance implementation report

Task: Cernic Licensing and Project Governance v1.0, 2026-12-16.

**Status: implemented, verified and staged for operator review.** The operator supplied the copyright notice and authority confirmation, accepted the audit/specification boundaries/governance implementation, and authorized completion. No commit, push, merge, tag, publication or release was created. This report is an implementation and initial audit record, not professional legal review.

## A. Baseline

| Item | Observed state |
|---|---|
| Branch | `main` |
| HEAD | `a3b83660a4c4daaccddad298af452e3e5098fed9` |
| Latest applicable local release tag | `v0.17.0`, pointing at HEAD |
| Production package/compiler | `cernic` 0.17.0; native smoke output confirms `cernic 0.17.0` |
| Laboratory package | `cernic-lab` 0.1.0; `publish = false` |
| Development toolchain | Rust 1.99.1, pinned in `rust-toolchain.toml` |
| Production MSRV | Rust 1.97; tested with installed 1.97.0 |
| Laboratory MSRV | Not separately declared or established; tested with 1.99.1 |
| Initial working tree | Clean: no staged, unstaged or nonignored untracked files |
| Workspace structure | Two separate single-package Cargo roots; no shared `[workspace]` or inherited package metadata |
| Cargo manifests | Root `Cargo.toml` and `cernic-lab/Cargo.toml`; both have their own tracked `Cargo.lock` |

Inspection used `git status --short`, `git diff --cached --stat`, `git diff --stat`, `git branch --show-current`, `git rev-parse HEAD`, `git describe --tags --abbrev=0`, `git rev-parse 'v0.17.0^{commit}'`, `git tag --sort=-version:refname`, `git ls-tree -r HEAD`, `rg --files --hidden` with generated/Git exclusions, and content searches for license/copyright/attribution/import/specification markers. Available Git author/committer identities and commit messages were inspected across local refs. No applicable AGENTS.md was found in the repository or checked parent directories.

Tracked structure: root manifests, lockfile, README, CONTRIBUTING, ROADMAP, toolchain and Git configuration; `.github/workflows/ci.yml` and four preparation/smoke scripts; `src/`, `tests/` with fixtures and support, 26 `examples/`; `docs/spec/` (nine subject documents), `docs/architecture/` (compiler, verification, experiments), `docs/open-questions.md`; and `cernic-lab/` source, integration tests, helper tool, manifest, lockfile and README. `.git/`, `target/` and `outputs/` are local/generated areas, not relicensed third-party source directories. Existing documentation uses descriptive lowercase hyphenated filenames, so proposed governance files follow that convention rather than introducing an ADR numbering process.

The README still describes v0.17.0 as under development, while the actual local tag points to HEAD. This task uses the Git and package state as its baseline and does not alter release-status wording or assume a later release.

## B. Licensing and ownership audit

No tracked LICENSE, COPYRIGHT, DCO, trademark or governance policy existed. Neither package declared a license. The root README explicitly said no license file was included. CONTRIBUTING contained an established development/CI process but no DCO or contribution licensing requirement. No existing license commitments or conflicting project notices were identified in searched tracked files or available commit messages.

Available authorship history names only `bburd <51426310+bburd@users.noreply.github.com>`; committer identities additionally include GitHub's automated merge identity. The initial commit is `f004887` (2026-11-27); the substantive compiler development baseline is `9ecad9b` (2026-12-12). These are historical observations, not proof of legal ownership, legal name, employment rights or authority to license every file. No independently named external contribution was identified, but its absence cannot establish sole ownership.

The laboratory README and `docs/architecture/experiments.md` explicitly identify import from reconciled LAB-004 and refer to frozen archives outside this repository. Language subject documents refer to accepted earlier decisions/refinements. Those external archives and their provenance were not available as authoritative evidence in this repository audit. No author/company/foundation copyright owner or copyright year has been invented.

**Operator confirmation received:** Benjamin Burd described Cernic as an independently developed personal project created from the ground up under the operator's direction using OpenAI ChatGPT and Codex as AI-assisted development tools, and expressly approved:

```text
Copyright (c) 2026 Benjamin Burd
```

The operator confirmed, to the best of the operator's knowledge, the necessary rights and authority to license original Cernic material, including original earlier-workspace imports and applicable rights in AI-assisted material. This authorization covers rights the operator holds, preserves third-party licenses/attribution, and does not assert exclusive copyright over material not legally eligible for copyright protection. The operator also accepted the audit, proposed specification boundaries and governance implementation. This resolves the implementation hold; it is operator authorization, not an independent legal determination of title or copyrightability. No adverse ownership claim or material licensing conflict was identified. No legal entity or copyright owner beyond the approved notice is invented.

No vendored dependencies, submodules, third-party graphics/fonts or explicitly attributed external document imports were found in tracked content. This negative search finding is not a provenance guarantee. Dependencies reside in Cargo's external cache. See the complete [49-package dependency inventory](dependency-licenses.md), including direct/transitive/build/target classification, declared license strings, obligations and missing/ambiguous metadata, and the [third-party notice collection](../../THIRD-PARTY-NOTICES.md).

No obvious incompatible dependency license was found. Specific open audit items are the legacy `fnv` license expression; six upstream crates missing packaged license texts; additional Unicode attribution; `libm` per-source notices; and actual binary/toolchain/system-runtime redistribution scope. These do not by themselves establish a conflict with licensing original Cernic material. Confirm complete attribution for a particular distributed artifact before claiming redistribution compliance.

## C. Implementation summary

All approved LIC-001 through LIC-018 decisions are recorded in [the licensing policy](licensing-policy.md), with approval provenance, exact boundaries, rights retained by contributors, commercial/proprietary use, patent protections and their limits, downstream program/output treatment, identity policy, future work and operator approval for policy changes. No additional license restriction or custom runtime exception is introduced.

- Complete standard MIT and Apache 2.0 texts are present at the root. MIT uses the exact operator-approved notice. Apache includes all nine sections and its standard appendix without substituting a project-specific version.
- [COPYRIGHT](../../COPYRIGHT) preserves respective holders' rights, no assignment, third-party terms and independently developed downstream software. It records the limits of authorization for AI-assisted and potentially uncopyrightable material.
- [The specification notice](../spec/LICENSE.md) explicitly lists the nine existing language subject documents under CC-BY-4.0; reusable source examples use MIT OR Apache-2.0. Architecture, verification, experiments, tutorials and external frozen archives remain distinct. Licensing does not change the normative/provisional status of any text. No documents were reorganized.
- [CONTRIBUTING](../../CONTRIBUTING.md#contribution-licensing-and-certification) requires contributions under both software licenses, CC BY 4.0 for designated specification content, prospective canonical [DCO 1.1](../../DCO) certification, rights/provenance disclosure and preservation of notices. No copyright assignment or CLA is required. Existing development instructions are preserved exactly.
- [TRADEMARKS](../../TRADEMARKS.md) permits lawful references, teaching, commercial support, interoperability, official-release redistribution and independently branded forks while addressing misleading endorsement and confusing branding. It claims no registration, completed clearance or unverified ownership of assets.
- [DCO enforcement](dco-enforcement.md) is a separate, unactivated recommendation covering PR behavior, historical commits, automated contributions, corrections and required permissions. No workflow, app or setting was changed.
- Both independent Cargo manifests now declare `license = "MIT OR Apache-2.0"`. There is no shared workspace metadata to inherit. Names, versions, dependencies, features, MSRV and laboratory `publish = false` are unchanged.
- Root README licensing guidance links the licenses, specification notice, copyright, trademark, DCO/contributor policy, governance and audit. The laboratory README explains local license copies and corrects its existing specification-index anchor. License/copyright copies are included in the laboratory's standalone package.
- [The dependency inventory](dependency-licenses.md) covers all 49 resolved external packages. [Third-party notices](../../THIRD-PARTY-NOTICES.md) group 23 distinct selected packaged texts and 65 distinct leading libm source-attribution blocks. Existing upstream text is preserved; no Apache NOTICE file was manufactured. These files do not claim that all artifact-specific redistribution obligations have been discharged.

The complete MIT terms were obtained from the [operator-specified OSI source](https://opensource.org/license/mit), with only the approved notice filled in and ordinary quote/line-wrap formatting normalized. Apache terms and appendix were checked against the [canonical Apache text](https://www.apache.org/licenses/LICENSE-2.0.txt), including normalized-word equality with the local complete standard text. DCO matches the [canonical DCO site](https://developercertificate.org/). The specification notice links the [CC BY 4.0 legal code](https://creativecommons.org/licenses/by/4.0/legalcode), as authorized by the requested scoped-notice option; no improvised CC license text was substituted.

Direct Python downloading initially encountered sandbox DNS denial; an approved escalated retry reached OSI but received HTTP 403. The web tool supplied canonical text verification. The remote license at Wasmtime revision `b8fda1ac3663af015d430147be1c70ca56a664c1` was unavailable; matching-revision cached sibling texts provide supporting evidence, and the remaining attribution verification is disclosed in the inventory. Git staging required the authorized escalation because the workspace sandbox makes `.git` read-only.

## D. Complete changed-file inventory

Relative to the original HEAD: **14 added, 5 modified, 0 removed**. All 19 files belong to this task and are staged.

| Status | File | Purpose |
|---|---|---|
| Added | `LICENSE-MIT` | Complete MIT terms with approved Benjamin Burd notice |
| Added | `LICENSE-APACHE` | Complete standard Apache 2.0 terms and appendix |
| Added | `COPYRIGHT` | Respective ownership, authorization limits and downstream boundaries |
| Added | `DCO` | Canonical Developer Certificate of Origin 1.1 |
| Added | `TRADEMARKS.md` | Project identity, permitted references, confusion safeguards and outstanding clearance |
| Added | `THIRD-PARTY-NOTICES.md` | Selected upstream license and attribution texts |
| Modified | `Cargo.toml` | Production SPDX license metadata only |
| Modified | `CONTRIBUTING.md` | Contribution licenses and prospective DCO, preserving development workflow |
| Modified | `README.md` | Concise licensing explanation and policy/audit links |
| Added | `cernic-lab/LICENSE-MIT` | Identical MIT copy for the independent laboratory package |
| Added | `cernic-lab/LICENSE-APACHE` | Identical Apache copy for the independent laboratory package |
| Added | `cernic-lab/COPYRIGHT` | Identical copyright statement for standalone packaging |
| Modified | `cernic-lab/Cargo.toml` | Laboratory SPDX license metadata only |
| Modified | `cernic-lab/README.md` | License links, copy synchronization guidance and corrected specification anchor |
| Added | `docs/spec/LICENSE.md` | Explicit CC BY 4.0 scope and software-example distinction |
| Added | `docs/governance/licensing-policy.md` | Approved LIC-001 through LIC-018 and governance policy |
| Added | `docs/governance/dco-enforcement.md` | Future enforcement recommendation without activation |
| Added | `docs/governance/dependency-licenses.md` | Versioned dependency licensing inventory, obligations and uncertainties |
| Added | `docs/governance/licensing-report.md` | This baseline, audit, implementation, verification and review record |

Raw logs, metadata snapshots, earlier drafts and temporary audit/verification scripts remain under already-ignored `outputs/`; local package-validation archives remain under ignored `target/package/` directories. None are staged, and no permanent tool or dependency was introduced.

## E. Verification results

The established local Windows x86-64 MSVC matrix passed both before and after implementation. Every command below exited 0; test counts are sums of Cargo's summaries, with zero failures and zero ignored tests. Post-implementation checks ran after license metadata changes; subsequent edits only finalized documentation, which was checked separately.

| Working directory | Exact command | Baseline | After implementation |
|---|---|---|---|
| Root | `cargo fmt --all -- --check` | Pass | Pass |
| Root | `cargo test --locked --all-targets` | 379 passed / 29 test binaries | 379 passed / 29 test binaries |
| Root | `cargo clippy --locked --all-targets -- -D warnings` | Pass | Pass |
| Root | `cargo test --locked --release --all-targets` | 379 passed / 29 test binaries | 379 passed / 29 test binaries |
| Root | `cargo +1.97.0 test --locked --all-targets` | 379 passed / 29 test binaries | 379 passed / 29 test binaries |
| `cernic-lab` | `cargo fmt --all -- --check` | Pass | Pass |
| `cernic-lab` | `cargo test --locked --offline --all-targets` | 170 passed / 21 test binaries | 170 passed / 21 test binaries |
| `cernic-lab` | `cargo clippy --locked --all-targets -- -D warnings` | Pass | Pass |
| `cernic-lab` | `cargo test --locked --offline --release --all-targets` | 170 passed / 21 test binaries | 170 passed / 21 test binaries |
| Root | `pwsh -NoProfile -File .github\scripts\smoke-windows.ps1` | 26 examples pass | 26 examples pass |
| Root | `cargo test --locked --doc` | Pass; 0 doc tests | Pass; 0 doc tests |
| Laboratory (see equivalent baseline invocation below) | `cargo test --locked --offline --doc` | Pass; 0 doc tests | Pass; 0 doc tests |

The exact baseline laboratory doc-test invocation from root was `cargo test --manifest-path cernic-lab\Cargo.toml --locked --offline --doc`; the final invocation above ran from `cernic-lab`. Smoke used `RUSTUP_TOOLCHAIN=1.99.1-x86_64-pc-windows-msvc`, `CI_RUST_TARGET=x86_64-pc-windows-msvc` and `CARGO_BUILD_TARGET=x86_64-pc-windows-msvc`, matching CONTRIBUTING. The compiler printed `cernic 0.17.0`; factorial returned 120, gcd 21 and the other 24 examples 42. Other checks used the pinned/default host unless explicitly selecting 1.97.0.

Metadata and packaging commands (root working directory), all exit 0:

```text
cargo metadata --locked --offline --format-version 1
cargo metadata --manifest-path cernic-lab\Cargo.toml --locked --offline --format-version 1
cargo metadata --locked --offline --all-features --format-version 1
cargo metadata --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1
cargo metadata --locked --offline --filter-platform x86_64-unknown-linux-gnu --format-version 1
cargo package --locked --offline --allow-dirty --list
cargo package --manifest-path cernic-lab\Cargo.toml --locked --offline --allow-dirty --list
cargo package --locked --offline --allow-dirty --no-verify
cargo package --manifest-path cernic-lab\Cargo.toml --locked --offline --allow-dirty --no-verify
```

Both main metadata commands were run before and after implementation. Full resolved graphs, versions and dependency package metadata compare equal; the only package metadata differences are the two intended license fields. Default and all-features baseline graphs also match. Target-filtered metadata covers the two supported hosts without claiming Linux-native execution.

Local archive creation validated future package contents without publishing: production has 218 files and laboratory 69. Both archives carry `LICENSE-MIT`, `LICENSE-APACHE` and `COPYRIGHT`, and normalized Cargo metadata reports the intended SPDX expression and unchanged version. License/copyright contents were compared with the root and laboratory copies. The production package additionally includes the specification licensing notice, governance, DCO, contributor guidance and third-party notices. `--no-verify` avoids a redundant archive build; the full source test matrix was run separately. The laboratory remains `publish = false`.

Additional integrity checks:

- `python outputs\licensing\verify_integrity.py`: passes canonical MIT/Apache/DCO text checks, root/laboratory copy equality, license-only manifest comparison, unchanged lockfiles, exact preservation of prior CONTRIBUTING instructions, all 18 policy decisions, nine-document specification scope, and preservation of implementation/tests/architecture/specification/CI bytes.
- A temporary Markdown validator checks all 24 repository Markdown files and their relative links/anchors; no missing targets remain. The existing laboratory README anchor was corrected. `ROADMAP.md` already used Windows-1252; the checker read that encoding and verified its original bytes were unchanged. No documentation encoding conversion was made.
- Temporary JSON comparison verifies before/after metadata equality after accounting only for the approved license fields; archive inspection verifies file contents and package metadata. Third-party text blocks are checked against cached upstream source/license files rather than rewritten as summaries.
- `git diff --cached --check`: passes. Complete changed-file scope and content were reviewed, including all five existing-file diffs, governance and boundary text, canonical license equality and upstream-notice preservation. No conflicting active repository license statement remains.
- `git diff --exit-code HEAD -- Cargo.lock cernic-lab/Cargo.lock src tests examples .github rust-toolchain.toml ROADMAP.md docs/architecture docs/open-questions.md`: passes. The nine original specification files also compare unchanged. The only new specification-directory file is the explicit licensing notice.

Environment and scope limits: incremental-cache hard-link warnings occurred in baseline and final compilation/Clippy runs; Rust successfully copied files instead. Strict Clippy still exited 0, with no lint suppression or test weakening. Cargo packaging warned about pre-existing missing descriptive/homepage/repository metadata, which was outside this task and left unchanged. The local documentation checker initially needed adjustment for the existing Windows-1252 roadmap; this was a checker limitation, not a repository regression. No baseline or post-implementation test failure occurred.

The inspected CI workflow has Windows Server 2025 and Ubuntu 24.04 primary jobs on Rust 1.99.1, plus two Rust 1.97.0 production jobs. Only the local Windows matrix was executed here. Linux-native execution and hosted CI were not run or triggered; prior documented hosted successes are not represented as this task's results. No DCO enforcement appears in the tracked workflow; installed GitHub apps, remote branch rules and other server settings were not enumerated or changed.

## F. Scope compliance

Compiler implementation, runtime behavior, language semantics, architecture and existing tests remain unchanged. No dependency, feature, package name/version, MSRV, lockfile, toolchain or release configuration changed. Initial operator state was clean; no operator changes were discarded or reset. No commit, push, merge, tag, publication, release, history rewrite, trademark registration, entity formation, GitHub app installation or repository-setting change occurred. No next compiler milestone was started.

## G. Outstanding decisions and limitations

- Copyright holder/authority: **resolved for this implementation by the operator's explicit notice and qualified authorization** recorded in section B. This does not independently adjudicate copyrightability, employer rights or third-party title. No unresolved specific ownership conflict was identified.
- Specification scope: **accepted by the operator** for the nine named subject documents, with the reusable-source-example distinction. No disputed boundary remains for this task; future documents require explicit designation.
- Third-party terms: no known material incompatibility; `fnv`'s legacy expression, six crates with missing local license texts, `libm`/Unicode attribution and actual artifact/toolchain/system-runtime obligations remain explicit review items in the inventory. The operator accepted the audit; this is not blanket clearance of future distributions.
- Trademark ownership/clearance, possible registration, and professional intellectual property/licensing review remain outstanding. No clearance, registration or verified branding ownership is claimed.
- Future DCO enforcement needs separate approval before a check/app or required-status setting is activated. Historical commits are not subject to retroactive sign-off.
- Runtime embedding, static linking, generated-code obligations and any possible runtime exception need future review; no custom exception is adopted now.
- Automated dependency policy/compliance, patent-policy refinement, commercial services/tooling, possible legal entity formation, maintainer succession and long-term governance remain considerations rather than implemented structures or commitments.

These future considerations do not block the approved licensing adoption absent a concrete rights conflict. No such conflict was found during this initial audit. The staged implementation awaits the operator's final review; no further legal or organizational action is authorized by this task.

## H. Final repository state

Branch: `main`. HEAD: `a3b83660a4c4daaccddad298af452e3e5098fed9`. Latest applicable local tag: `v0.17.0`. All remain unchanged.

Staged: 19 licensing/governance files (14 added, 5 modified). Unstaged: none. Nonignored untracked: none. Existing operator changes were preserved; the three audit files staged in the first part of this task were completed in place. Ignored audit evidence/drafts in `outputs/` and local package/build artifacts in `target/` are intentionally not staged.

Final `git status --short`:

```text
M  CONTRIBUTING.md
A  COPYRIGHT
M  Cargo.toml
A  DCO
A  LICENSE-APACHE
A  LICENSE-MIT
M  README.md
A  THIRD-PARTY-NOTICES.md
A  TRADEMARKS.md
A  cernic-lab/COPYRIGHT
M  cernic-lab/Cargo.toml
A  cernic-lab/LICENSE-APACHE
A  cernic-lab/LICENSE-MIT
M  cernic-lab/README.md
A  docs/governance/dco-enforcement.md
A  docs/governance/dependency-licenses.md
A  docs/governance/licensing-policy.md
A  docs/governance/licensing-report.md
A  docs/spec/LICENSE.md
```

## I. Suggested commit message

```text
docs(governance): establish Cernic licensing and contribution policy
```

No commit has been created. Work stops here for operator review and approval; no next compiler milestone is started.
