# Licensing and project governance

Version: 1.0. Status: approved project policy; implementation subject to operator review.
Approval provenance: the project operator's “Cernic: Licensing and Project Governance v1.0” instruction in the 2026-12-16 repository task approved LIC-001 through LIC-018 below. The operator subsequently approved the audit, proposed specification boundaries and implementation, supplied the Benjamin Burd copyright notice, and confirmed licensing authority to the best of the operator's knowledge, including applicable rights in AI-assisted material and earlier-workspace imports. This authorization applies only to rights held by the operator, preserves third-party terms and does not assert exclusive copyright in material ineligible for copyright protection. This is not professional legal review. The [implementation report](licensing-report.md) records the baseline, ownership evidence, confirmation and verification.

## Purpose and scope

Cernic aims to support broad commercial and noncommercial adoption, a freely available official open-source toolchain, clear contributor obligations, protected project identity and future commercial opportunities with minimal administration. This policy establishes licensing and contribution practices; it changes no language semantics, architecture, compiler behavior or release approval process.

The canonical license texts control the grants. This explanatory policy adds no conditions to those licenses. Third-party material retains its own terms. No company, foundation, steering committee or other legal organization is established by this policy.

## Approved decisions

| ID | Scope | Accepted decision |
|---|---|---|
| LIC-001 | Compiler | MIT OR Apache-2.0 |
| LIC-002 | Runtime | MIT OR Apache-2.0 |
| LIC-003 | Standard library | MIT OR Apache-2.0 |
| LIC-004 | Development tools | MIT OR Apache-2.0 |
| LIC-005 | Research laboratories | MIT OR Apache-2.0 |
| LIC-006 | Language specification | CC-BY-4.0 |
| LIC-007 | Technical documentation | MIT OR Apache-2.0 |
| LIC-008 | Examples and tests | MIT OR Apache-2.0 |
| LIC-009 | Project identity and branding | Separate trademark policy |
| LIC-010 | Contributor certification | Developer Certificate of Origin 1.1 |
| LIC-011 | Copyright assignment | Not required |
| LIC-012 | Commercial use | Permitted under applicable license terms |
| LIC-013 | Upstream contributions | Encouraged but not required |
| LIC-014 | User-generated programs | No licensing obligations imposed merely through use of Cernic |
| LIC-015 | Contributor copyright | Retained by respective copyright holders |
| LIC-016 | Proprietary forks | Permitted under applicable license terms |
| LIC-017 | Future commercial offerings | Permitted |
| LIC-018 | Official open-source toolchain | No licensing fees or royalties for exercising granted license rights |

Runtime and standard-library decisions also guide future original project components; they do not imply that separate runtime or standard-library packages already exist.

## Licensing boundaries

Original Cernic software and technical documentation are offered under [MIT](../../LICENSE-MIT) **OR** [Apache 2.0](../../LICENSE-APACHE), at the recipient's choice. The SPDX expression is `MIT OR Apache-2.0`. Recipients need comply with their chosen license, not both; contributions to this material must be available under both so that downstream recipients retain that choice.

| Material | License / boundary |
|---|---|
| Compiler, original runtime/standard-library material, tools, configuration, tests and examples | MIT OR Apache-2.0 |
| `cernic-lab` source, tools, tests and explanatory README | MIT OR Apache-2.0; independent package, no semantic authority implied |
| Nine existing language subject documents listed in [the specification notice](../spec/LICENSE.md) | CC-BY-4.0 for prose, tables and grammar, with the reusable source-example licensing described there |
| `docs/architecture/`, including accepted implementation direction and verification/experiment documents | MIT OR Apache-2.0; not the language specification |
| README, CONTRIBUTING, ROADMAP, `docs/open-questions.md`, governance, tutorials and other technical documentation | MIT OR Apache-2.0 unless explicitly identified otherwise |
| Historical working documents / frozen archives outside this repository | Not relicensed by this repository policy |
| External material, license texts, DCO text and reproduced upstream notices | Their respective terms and notices; no claim of Cernic ownership |
| Project names, logos and branding | Separate [identity policy](../../TRADEMARKS.md); copyright and trademark rights are distinct |

Licensing a subject document does not make its provisional grammar, implementation notes or deferred proposals normative. Accepted semantic contracts and their existing qualifications remain unchanged. New specification documents must be explicitly designated in the specification notice; a directory name alone must not silently reclassify research or implementation material. No existing documentation is moved to establish these boundaries.

## Copyright and contributor certification

[COPYRIGHT](../../COPYRIGHT) records that copyright remains with the respective holders. Contributors retain their copyright unless separately agreed, and no copyright assignment or Contributor License Agreement is required. A Git author or committer entry is evidence of repository history, not conclusive proof of copyright title or licensing authority. Uncertain rights must be resolved with the operator before affected material is licensed or accepted.

[CONTRIBUTING](../../CONTRIBUTING.md#contribution-licensing-and-certification) adopts [DCO 1.1](../../DCO) prospectively. Contributors certify their right to submit under both software licenses or, for designated specification content, CC BY 4.0. Reusable specification source examples follow the software contribution terms. Externally sourced or separately licensed material must be disclosed with its provenance and notices and approved before inclusion; it must not be represented as original Cernic work.

Historical commits do not require retroactive sign-off. No history rewrite or mandatory DCO check is authorized by this policy. The [future enforcement recommendation](dco-enforcement.md) requires explicit operator approval before activation.

## Commercial use, forks and future offerings

Commercial and noncommercial use, proprietary modifications and independently branded forks are permitted under the applicable license terms. Organizations may distribute or sell their implementations and services while complying with licenses for material they incorporate. Neither MIT nor Apache 2.0 requires publishing proprietary modifications or contributing them upstream. Upstream collaboration is encouraged, not required.

The official open-source toolchain carries no licensing fees or royalties for exercising the granted rights. Fees for distribution, support, training, hosting, warranties or separately offered tooling are compatible with that policy. Future commercial offerings are permitted, not promised. This policy does not give maintainers authority to relicense another contributor's work outside the rights actually granted. Independently developed proprietary improvements may have separate intellectual property rights.

Existing grants cannot be withdrawn arbitrarily from recipients who remain compliant with their applicable terms. Apache's express irrevocability and termination provisions remain as written; any policy change cannot retroactively erase existing permissions. This is not a guarantee of indefinite maintenance, hosting or free services.

## Patent protection and its limits

[Apache 2.0 section 3](https://www.apache.org/licenses/LICENSE-2.0.txt) expressly licenses patent claims licensable by a contributor that are necessarily infringed by its contribution alone or in combination with the work to which it was submitted. If a recipient institutes patent litigation (including a cross-claim or counterclaim) alleging that the work or an incorporated contribution constitutes direct or contributory patent infringement, patent licenses granted to that recipient under Apache 2.0 for that work terminate as of filing.

[MIT](https://opensource.org/license/mit) contains no equivalent express patent grant or patent-litigation termination provision. Dual licensing lets a recipient choose MIT instead of Apache 2.0; the Apache patent mechanism is not an added restriction on the MIT choice. Neither license grants blanket immunity from patent litigation, clears third-party patents, or guarantees a recipient cannot be sued. Separately developed proprietary improvements may carry separate patent rights. This policy adds no patent restriction or anti-commercial condition.

## Identity and third-party material

The [trademark policy](../../TRADEMARKS.md) distinguishes official releases from independent implementations while preserving lawful descriptive and nominative use. Software permissions are not a general grant of branding or endorsement rights. Registration, ownership of any proposed logo and trademark clearance are not established by this policy.

The [dependency inventory](dependency-licenses.md) and [third-party notices](../../THIRD-PARTY-NOTICES.md) identify known third-party licenses, redistribution obligations and gaps. Cernic's dual license does not relicense dependencies. Preserve upstream copyright, license and applicable NOTICE material; inspect each actual source or binary distribution rather than treating metadata as a legal determination. Material licensing conflicts must be reported and affected licensing changes stopped pending resolution.

## Programs written or compiled using Cernic

Writing or compiling a program with Cernic does not, by itself, impose Cernic's license on that program. Users may license independently developed programs as they choose, including proprietary and commercial licenses. Cernic claims no ownership of independently developed downstream software.

Incorporated third-party code retains its terms. Distributed runtime or standard-library components can carry applicable license obligations. Compiler output containing copyrightable portions of licensed project material may require separate consideration; use of a compiler is not an automatic exemption from every obligation. Runtime embedding, static linking and generated code require distribution-specific review. No custom runtime exception is introduced here; any future exception requires separate rights analysis and operator approval.

## Policy changes and outstanding work

Propose changes through the existing contribution/review process, stating the scope, rationale, rights affected and compatibility with prior grants. The project operator must explicitly approve changes to this policy, license boundaries or enforcement activation. Obtain necessary rightsholder authorization before changing terms for material they own. Preserve prior decisions and grants in Git; do not rewrite history to erase them. Existing architectural review, regression tests, formatting, strict Clippy, MSRV and release approval practices remain in [CONTRIBUTING](../../CONTRIBUTING.md).

Outstanding considerations, not implemented decisions:

- Professional intellectual property and licensing review.
- Trademark clearance, verified branding ownership and possible registration.
- Possible future legal entity formation; no entity is created or presumed.
- Future commercial services and tooling without an announced product commitment.
- Automated DCO enforcement and repository permissions.
- Dependency licensing policy and automated compliance checks.
- Runtime redistribution, static linking, generated-code obligations and whether any future exception is appropriate.
- Potential patent-policy refinements consistent with granted rights.
- Long-term governance, maintainer succession and any future organizational structure.

These considerations are not adoption blockers unless a concrete rights conflict prevents lawful licensing. Unresolved audit findings remain explicit in the implementation report.
