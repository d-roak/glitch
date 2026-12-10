---
title: Research workflow
description: Follow a hypothesis from draft through independent validation and an owner-reviewed paper-forward decision.
order: 1
---

glitch uses archived data and paper accounting to try to falsify crypto strategy hypotheses. Research and paper runs keep live eligibility false.

| Stage | Record and hand off |
| --- | --- |
| Plan the cohort | Fix the commit, dataset identities and hashes, chronological cutoffs, point-in-time universe, allowed candidates, costs, and proposer and validator model families. The owner sets maximum ideas, aggregate agent-hours and spend. Stop starting work when a limit or missing usage record prevents accounting for it. |
| Draft the idea | In **Strategies → Gate status**, write the hypothesis, rationale and failure mode. Keep a file-backed journal before testing, including abandoned ideas and missing data. A dashboard draft enters the Lab funnel only through the Lab journal workflow. |
| Develop and freeze | Test components individually before combining them. Use development data for causal signals and accounting tests. Pin the code, declaration, input hashes, engine and environment. Write the [Lab idea record](../../../crates/glitch-lab/README.md#hypothesis-journal-and-funnel) against the declaration, then freeze it and seal the holdout. |
| Validate | Reconcile [the trial count](trials.md). After owner authorization, evaluate the frozen declaration through the [eight gates](gates.md). A validator from a different model family reviews the frozen evidence and records the verdict. Preserve failed, incomplete and contaminated results. |
| Review | Use the [evidence viewer](viewer.md) to trace a verdict to its declaration and ledger. Only the owner can sign a dated paper-forward plan for a survivor. Set duration, modeled costs, comparable Sharpe and drawdown measures, and halt limits before starting. |

For a first gated result, start with one candidate whose mechanics fit the gate. Use the same cohort label in the file journal and the Lab idea record. Include the exact proposing model and its known cutoff. If either the cutoff or a required cost is unavailable, retain the attempt and block approval. Choose a [fresh holdout](windows.md) and give the validator the frozen inputs and recorded verdict. Stop at rejection, contamination or incomplete evidence. A cohort with zero approvals is a valid outcome.

For paper-forward, halt and demote if the completed measurement has Sharpe below half the tested value or drawdown at least twice the expected magnitude. The loop's `STOP` file halts research and paper activity. See the [operating procedure](../../research-loop.md#human-promotion-and-halt) for breach handling and owner review.
