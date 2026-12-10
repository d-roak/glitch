# Nightly research loop

The loop uses glitch's archived data and paper accounting to try to falsify
strategies. It uses `glitch-stats`, `glitch-lab`, `glitch-store`,
`glitch-engine` and `glitch-py`. Python is for strategy testing under
[ADR #161](https://github.com/glitch-trading/glitch-core/issues/161). The owner starts and
schedules runs after real data is available. Live eligibility stays `false`.

| Role | Handoff |
| --- | --- |
| [Alpha Researcher](https://github.com/glitch-trading/glitch-research/blob/main/agents/alpha-researcher.md) | Journaled hypotheses with rationale, evidence and falsifier. |
| [Quant Developer](https://github.com/glitch-trading/glitch-research/blob/main/agents/quant-developer.md) | Frozen declaration, technique, tests and reproducibility manifest. |
| [Validator](https://github.com/glitch-trading/glitch-research/blob/main/agents/validator.md) | Independent paper verdict with eight gate results and evidence. |
| [Operator](https://github.com/glitch-trading/glitch-research/blob/main/agents/operator.md) | Owner-signed paper promotion, halt, demotion or resumption record. |

Apply the [agent constitution](https://github.com/glitch-trading/glitch-research/blob/main/agents/constitution.md) at every handoff.

## Nightly declaration and budget

Before starting, record a cohort ID, repository commit, archived dataset
identities and hashes, chronological cutoffs, point-in-time universe, allowed
signal families and parameters, costs, and the strategy author and intended
validator model families. The owner supplies hard maxima for ideas (count),
agent time (aggregate agent-hours, including parallel work), and spend
(currency and maximum amount across roles, including retries). Reserve time
and spend before work starts and reconcile actual usage at handoff. Missing
limits, unaccountable usage or insufficient remaining budget stop new work.
Close the journal with measured usage and the reason any work stopped. An
incomplete verdict cannot advance. A zero-approval night is success.

Test and record each component on its own before any blend. Each new
combination, parameter set, universe or separate performance replication
adds to the trial count. The declared search space may include:

| Family | First isolated hypothesis |
| --- | --- |
| Trend | Time-series momentum on completed returns. See the [published-rule replication](experiments/replication-001.md). |
| Mean reversion | Trade only when absolute z-score of price versus its trailing rolling mean exceeds 2, in the direction of reversion. Freeze lookback and warm-up. See the [daily reversal study](experiments/ibs-001.md) for related work. |
| Carry | Known funding or yield net of modeled costs. See the [carry study](experiments/carry-001.md). |
| Event/text | An archived listing, announcement or text signal with point-in-time availability. See the [new-pair study](experiments/solana-new-pair-001-trial-plan.toml) for an event-based example. |

Use the [gate's supported accounting](../crates/glitch-lab/README.md#paper-validation-gates).
When a candidate needs funding, variable sizing or other unsupported
mechanics, keep the attempt and its limitation in the journal and block
approval. Dropping required costs invalidates its evidence.

### Prior art

Check the license before reading source. Record the project, revision, URL,
license and the idea or failure mode learned. Read source for ideas only.
Never run, install, copy or depend on an external project. Treat a performance
claim as a fresh glitch hypothesis, rerun it through all eight gates and count
the attempt in N, even if the required inputs turn out to be unavailable.

- Backtesting.py, [AGPL license](https://github.com/kernc/backtesting.py/blob/master/LICENSE.md).
  Its [broker and simulation loop](https://github.com/kernc/backtesting.py/blob/master/backtesting/backtesting.py)
  illustrates why signal time and fill time must be stated independently.
- Point-in-time universes. Backtesting libraries that model asset lifetimes
  illustrate why universe membership and symbol identity need dates.

## Journal, freeze and gate

1. Open a file-backed journal entry before trying each candidate. Keep the
   hypothesis ID, cohort, rationale, falsifier, evidence paths, exact proposer
   model identifier and its knowledge cutoff. Base strategy proposals and
   tuning only on the supplied data. Leave the attempt blocked if the model
   cutoff is unknown. Append the
   outcome even if work is abandoned, fails or has missing data. Use one
   shared registry across cohorts and retain the whole record for every
   survivor, including declaration, artifacts, tests, verdict and owner action.
2. The developer prepares the technique and tests on development data, then
   links the entry with `glitch-lab ideas write idea.json study.toml registry.sqlite3`.
   Use the [journal schema](../crates/glitch-lab/README.md#hypothesis-journal-and-funnel).
   Pin the code commit, canonical declaration SHA-256, inputs and artifact
   hashes, engine identity, environment and commands. Freeze the declaration
   before evaluating it.
3. N counts every attempt, including failures, dead ends and interrupted or
   unavailable trials. Reconcile the file journal with the registry by trial
   identity, counting each attempt once, across cohorts. The gate's built-in
   N counts reserved attempts and recorded trial cells. An idea that dies
   before either exists still counts in the research journal. If the gate
   cannot reflect the true N at validation time, retain its output and block
   approval. Never invent trial records, overwrite verdicts or reset N.
4. Only the owner authorizes unsealing through the existing inspection
   procedure. The sealed holdout is read only inside the gate. The validator
   uses a different model family from the strategy author and receives frozen
   artifacts and gate output. Rejections never become tuning feedback on the
   same holdout. A read consumes the window even if evaluation fails.
5. The validator runs `glitch-lab gate` and writes only the verdict. Require
   all eight checks: one-bar delay, at least 100 round trips, positive returns
   at doubled costs, unseen final 30% with Sharpe ≥ 0.5, positive returns in
   at least five of six walk-forward windows, t-statistic > 3, deflated
   Sharpe ≥ 0.95, and net profit above the best frozen baseline by more than
   the declared margin. A holdout or walk-forward evaluation window that starts
   before the proposer cutoff makes the verdict `CONTAMINATED` and usable
   only as exploratory evidence. Data gathered prospectively under a frozen
   paper-forward plan is clean for this cutoff check. See the [lab contract](../crates/glitch-lab/README.md#paper-validation-gates)
   for units and split details. The validator may request a separately frozen
   confirmation at doubled costs, on fresh post-cutoff data, or across the
   walk-forward windows. Count each additional attempt and use the owner
   procedure for any new sealed window. The same declaration cannot be
   rerun and used as a new verdict.

## Human promotion and halt

Write the exit rule before entering each stage. The owner is the only person
who may promote a survivor and records the evidence and signature in the
journal.

| Stage | Entry and exit |
| --- | --- |
| Backtest | No capital. Exit with all eight gates passed and N reconciled, or record rejection/incompletion and stop. |
| Paper-forward | Owner signs a dated plan with minimum duration, modeled costs, and comparable Sharpe and drawdown measurements. Record the tested Sharpe, expected drawdown magnitude, return frequency, evaluation window and breach limits before starting. On a completed forward measurement below half the tested Sharpe or at drawdown ≥ twice the expected magnitude, halt and demote immediately. Halt on other material deviations or limit breaches before investigating. |
| Any live stage | Outside this loop. A separate explicit owner decision and audit would be required before defining or entering a live stage. |

Creating the single `STOP` file in the loop's run root is the global kill
switch. While present, stop scheduling and accepting work, halt strategies,
cancel queued and running research/paper jobs and all outstanding simulated
orders, and preserve the journal and paper positions for review. The owner
records the halt and verifies completion before considering resumption.
This is the contract for the future scheduler. In manual operation the
operator carries out the stop and cancellation. The file has no live venue
behavior.

## Schedule and morning brief

| Cadence | Work |
| --- | --- |
| Nightly | Declare budget and search space, research, freeze and gate new candidates. |
| Morning | Produce the brief from the journal and send pending paper decisions to the owner. |
| Hourly while running | Check the kill switch, limits and breaches; halt before investigation. |
| Weekly | Re-test promoted paper strategies on fresh post-cutoff evidence using frozen rules. Record the result; previously consumed windows stay consumed. |

The morning brief JSON below is an empty example. For a populated brief,
each item links to its journal record and evidence files with commit, data
hashes and declaration hash. Derive tested and approved counts from the
listed cohort records. Pick the top reject from the candidate retained
furthest through the funnel, breaking ties by journal ID. Recompute day P&L
net of modeled costs on UTC days from the paper ledger, using explicit units.
Use `null` for unavailable measurements and cite the missing input. Record the
source snapshot so every number can be rebuilt from the repository evidence.

```json
{
  "cohort": "example-empty",
  "utc_day": "2026-12-07",
  "journal_snapshot": null,
  "ideas_tested": 0,
  "ideas_approved": 0,
  "top_reject": null,
  "paper_strategies": [],
  "awaiting_owner_signature": []
}
```

A populated `top_reject` carries a hypothesis ID, failed gate and evidence
reference. Each paper row carries a strategy ID, net day P&L, its units,
breaches and evidence reference. Each pending signature carries the proposed
action, strategy ID and supporting verdict or halt record.
