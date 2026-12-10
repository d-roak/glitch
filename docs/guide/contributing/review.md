---
title: Review and merge
description: Prepare an issue branch and draft PR, then obtain the owner's approval before merging.
order: 5
---

# Review and merge

1. Start from a recorded issue. Preserve existing work. Branch from current
   main, for example `agent/issue-677`, and rebase before opening the PR.
2. Use a focused commit and a Conventional Commits PR title, for example
   `docs(guide): explain contributor checks`. The review merge uses the PR
   title as the squash commit subject.
3. Run [verification](testing.md) and the [dependency advisory check](../../../justfile)
   when changing dependencies.

   ```sh
   just audit
   ```

4. Push the issue branch and open a draft PR against main when authorized.
   Describe the change, list checks and pre-existing failures, and use
   `Fixes #677` only for complete work. For a partial slice, use
   `Refs #677` and list the outstanding work under **Remaining scope**.
5. The repository owner is the standing approver for this issue-agent flow.
   Present the review page for the current PR head after CI finishes.
   Hold approval for failing or pending checks, unresolved review changes, or
   an owner decision that is still needed. Changes to product direction,
   pricing, privacy or legal commitments, security or encryption, paid
   services, production access, destructive migrations, or architecture
   rewrites require an owner decision before dependent work.
6. Merge through the review helper after the owner replies in the task chat
   with the PR's approval code. A change request sends the PR back through
   checks and review. For any exception to the branch rules, follow
   [the repository policy](../../../AGENTS.md#direct-to-main-exception).

Trading and credential changes retain the
[separate safety and audit requirements](../../../AGENTS.md#workflow).
