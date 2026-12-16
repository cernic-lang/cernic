# Future DCO enforcement

Status: recommendation only, not activated. [DCO 1.1](../../DCO) sign-off is a prospective contribution requirement under [CONTRIBUTING](../../CONTRIBUTING.md#contribution-licensing-and-certification). This task does not install an app, change GitHub settings, modify workflows or require historical sign-offs.

## Proposed mechanism

After explicit operator approval, add a small GitHub Actions pull-request check that reads the pull request's commit list and validates `Signed-off-by: Name <email>` trailers. Define its identity-matching and exception rules in a reviewed change, then require its status through repository rules. Syntax checking cannot prove that a contributor has the legal rights certified by the DCO; maintainers must still review provenance.

Use the `pull_request` event and read-only access, including fork pull requests. Never execute PR-controlled code, install dependencies from the PR or expose secrets merely to examine commit metadata. Do not use a privileged `pull_request_target` job that checks out and runs untrusted contribution code. Handle commit-list pagination and report each missing or malformed trailer so contributors can correct it. Refresh results after new commits. If merge queues are later enabled, explicitly review their check behavior before making the check required there.

## Adoption and pull requests

Record an enforcement adoption commit/date and a trusted base history. Check new contribution commits introduced after adoption, excluding commits already in that trusted history. Grandfather existing history and explicitly decide the treatment of already-open PRs at activation. Do not retroactively reject or rewrite old releases or commits. Review squash/rebase merge behavior so contributor certifications remain available in the PR record and any final squash commit has appropriate genuine certification; a merge method must not fabricate someone else's sign-off.

Automated commits need an explicit documented rule approved at activation: use a narrowly identified bot/app identity and provenance, with certification by a responsible human who can actually make it, or an explicit reviewed exception. Do not accept arbitrary `bot` names or automatically append human certification to unreviewed generated work. The current repository contains no newly installed bot exemption or enforcement setting.

## Corrections and permissions

Contributors should create new commits with `git commit -s`. For an unmerged private contribution branch, an author may correct their own missing sign-off after actually agreeing to the DCO, coordinating any amendment with reviewers and the operator's history rules. A maintainer must not sign on another person's behalf. If rewriting a shared branch is inappropriate, use a documented attestation/correction process reviewed by maintainers rather than rewriting shared history. No historical repair is requested here.

The proposed Actions job needs repository contents read and pull requests read permissions, no secrets and no write access to source. Actions supplies the job's status; a separate status/comment integration would need separately justified check/status or PR-comment write permission. Changing workflows requires the normal repository contribution permissions; activating required status checks/rules requires repository administration or an approved custom role with permission to edit repository rules. Organization Actions/rules policies may also require an organization owner. No such permissions or settings are changed by this recommendation.

Before activation, review the exact implementation, fork behavior, automated-commit policy, correction process and GitHub permissions with the operator. An approved GitHub DCO app could be evaluated as an alternative, with its requested permissions reviewed separately; no installation is authorized by this document.

Reference documentation: GitHub's [workflow permissions](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#permissions), [pull-request event behavior](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#pull_request), and [branch-protection administration](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/managing-a-branch-protection-rule). Verify these against the chosen implementation at activation.
