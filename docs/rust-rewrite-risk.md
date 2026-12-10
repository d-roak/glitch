# Rust rewrite risk register and rollback plan

The [owner's 2026-12-06 decisions](https://github.com/glitch-trading/glitch-core/issues/161) establish the starting point. There is no running trading system to cut over. Rust becomes authoritative by module once tests, Clippy, dependency policy and audit pass and the owner approves the PR. Rust starts with new engine IDs and its own numeric and storage contracts. Historical comparisons can explain meaningful differences. Python compatibility, parity gates and dual-running are outside the acceptance criteria.

## Paper-only guarantee

Keep a credential-free, offline paper or research command working at every merge, including after a revert. Before accepting a stage, run its documented command against a fixed local fixture and check the output. Before Python retirement the existing synthetic CLI is the fallback smoke check. For example, from a clean checkout with the locked environment installed:

```sh
out="$(mktemp -d)"
uv run --offline python -c 'from quant.cli import main; raise SystemExit(main())' \
  research-polymarket --output "$out/scenarios.json" && test -s "$out/scenarios.json"
```

Record the exact Rust replacement command, fixture and expected output in the retirement PR before removing the Python fallback from the active tree. Synthetic output checks accounting and operability only. Keep live eligibility false, omit live-submit builds from CI, and use no credentials or funded accounts in verification. Commands default to paper or read-only. Tests, recovery checks and verification never submit orders.

## Risk register

Probability and impact are pending owner scoring for each row. The listed checks inform the scores and stage reviews.

| Risk | Mitigation and evidence |
| --- | --- |
| Rounding or unit errors change exposure, fees or settlement | Specify arithmetic and rounding per operation, verify integer ticks and lots at the venue boundary, and test accounting, rejection and overflow with independent expected values. Record engine IDs and document intentional result changes. |
| Rewrite loses previously audited safety properties | Relate rejection and state-machine tests to the original invariants. Require audit review of risk, signing, orders and credentials, plus public reference vectors for signing. |
| New journal loses intent or duplicates a recovery action | Test durable intent before submission, competing writer rejection, crash/restart and reconciliation by client ID. Unknown states consume risk budget. Verify recovery on disposable copies of Rust state. |
| Historical evidence loses its source or gets mistaken for new evidence | Preserve code, declarations, results, ledgers and reports in Git and the archive. Keep historical hashes intact and preserve rejected trials. Use the new manifest and engine ID for new runs. Previously inspected data stays ineligible as an untouched holdout. |
| Toolchain or CI costs grow beyond the project budget | Pin tools, use locked dependencies and measure cold and warm runs as in [#162](https://github.com/glitch-trading/glitch-core/issues/162). Record wall time and any billed usage against the owner-confirmed budget. |
| Venue protocol changes or signing has unintended side effects | Use the narrowly scoped signers specified in #161 and independent public vectors. Keep Polymarket single-leg FOK with explicit, separate credentials and no approvals, CTF or bridge. Keep Hyperliquid limited to the approved order and cancel actions. Live submission stays disabled. |
| Research dependency or binding failures break paper access | Keep data libraries in the research extra and outside the core wheel and money path. Test the core wheel separately and exercise the offline CLI path on the pinned toolchain. |
| Scope expands before a paper path is usable | Stage review around a runnable offline workflow and small module PRs. Review new features separately. Carry forward startup reconciliation under #197 and sequence the Rust strategy runner in #40 after #197 and #198. |
| Schedule slips or ownership of crate boundaries is unclear | Review crate boundaries early, keep PRs independently reviewable and record failed attempts, unresolved risks and which paper workflow still passes. |

## Rollback by stage

For a merged regression, identify the offending commit and any dependent commits, then prepare a revert PR from main. Revert dependent commits first when they rely on the broken change. Keep the affected feature disabled while preparing recovery. Test the revert with the normal repository checks and the stage's offline smoke command before seeking approval.

| Stage | Recovery | Verify before calling it recovered |
| --- | --- | --- |
| Core numerics, evidence and crate foundations | Revert the affected changes. Preserve all generated evidence with its original provenance. | Accounting and rejection tests pass. A fixed offline paper or research fixture runs. |
| Journals and execution interfaces | Revert the affected code. Preserve the journal and any unresolved intents. Run the reverted version with a fresh paper journal or a verified compatible disposable copy. If older code cannot read a journal, preserve the original and stop use of that journal until recovery is reviewed. | Restart and reconciliation checks pass on fixtures. No unknown intent is discarded or resent. Submission remains disabled. |
| Rust CLI, collectors and research workflows | Revert the affected workflow and use the last verified offline command. Keep new research outputs under their original engine and study IDs. | A fixed local fixture produces its expected output with no live access or credentials. |
| Python retirement ([#201](https://github.com/glitch-trading/glitch-core/issues/201)) | Tag the last Python commit `python-final` before the archive move and verify the tag resolves to the intended commit. Revert the retirement commit to restore the previous tree, or check out `python-final` in a separate worktree for historical offline research. Until the tag exists, recovery uses a revert and the last verified Git revision. | Confirm the archive and provenance remain intact. Rerun the offline smoke check at the recovered revision with isolated output and compatible fixtures. The historical checkout is for offline use and may require reconstructing the documented tooling. |

Git rollback changes source. Preserve existing journals, manifests and research artifacts separately. Keep venue state authoritative if a future, separately approved live system ever exists.

## When to pause, fall back or stop

1. **Arithmetic:** Pause the affected module if the decimal spike cannot establish a backend that meets explicit rounding, range and overflow requirements under the new engine IDs. Resume only with a reviewed backend or revised requirements.
2. **Money or evidence invariants:** After two documented attempts fail the same required invariant, bring both attempts and their failing evidence to the owner. Pause that module at the last verified paper-safe revision. Allow an immediate pause for a paper-only or evidence-integrity regression.
3. **CI or build budget:** If measured cold or warm runs or billed usage exceed the agreed budget, record the measurements, compare with the baseline and pause scope expansion pending the owner's decision. A job timeout is a technical limit. The project budget requires explicit confirmation.

At a trigger, the owner chooses whether to proceed with a revised plan, fall back to option B (Rust for money and evidence crates only, with the working offline research path preserved), or stop at the last verified paper-safe revision. The dated owner record still needs probability and impact scores, confirmation of the acceptance thresholds including the build budget, and the fallback decision. The archive/tag and Rust replacement smoke check are tracked with the retirement stage.
