# Phased execution for Glitch

**Status** Proposed for owner decision. Issue #678. This ADR grants no phase
approval and changes no live eligibility.

## Context

The Rust boundaries on main are offline. [`glitch-exec-hl`](../../crates/glitch-exec-hl/src/lib.rs)
has BTC replay and response parsing, [`glitch-exec-pm`](../../crates/glitch-exec-pm/src/lib.rs)
prepares single-leg fill-or-kill orders, and [`glitch-risk`](../../crates/glitch-risk/src/lib.rs)
supplies account and binary risk primitives. [`glitch-journal`](../../crates/glitch-journal/src/lib.rs)
commits pending intents before issuing single-use send permits and binds recovery
to the venue, network and account. A permit establishes durable identity. The
executor must independently enforce authorization and risk. The
[legacy execution notes](../execution.md) document operating assumptions and
gaps, including the daily-equity baseline. The current dashboard has no user
login. Tailnet access is insufficient for live controls.

## Phase gates

Require a dated, explicit owner approval before entering **each** phase,
including after a material strategy, policy, account or venue change. The
approval binds the release and frozen declaration hashes, scope, numeric limits,
expiry, evidence, and stop rules. Missing evidence, missing limits, or expired
authorization blocks promotion and arming. An independent reviewer records the
verdict. Live phases also require a separate execution and custody audit. A
failed gate halts or demotes the strategy and preserves its complete evidence.

| Phase | Activity | Evidence required before the next phase |
| --- | --- | --- |
| A. Paper-forward | Collect prospective public data and simulate a frozen strategy with causal inputs. No signing or order writes. | Enter only after the [existing research gates](../research-loop.md#human-promotion-and-halt) pass, including all eight Lab checks where applicable, the complete trial count and owner-controlled holdout handling. Before entry, freeze minimum duration, comparable return cadence, sample size, coverage, cost stress, net expectancy and uncertainty thresholds, and drawdown limits. Require new data, positive net expectancy under the declared cost gates, and results within those limits. Halt and demote below half the tested Sharpe at the completed measurement or at drawdown at least twice the expected magnitude. |
| B. Shadow | Record timestamped decisions, intended orders, risk outcomes, and the contemporaneous real book. Reprice at modeled arrival. Order transport and signing are absent. | Reproduce decisions from captured inputs and explain every mismatch. Require declared latency, data coverage, rejection and modeled drift bounds to pass. Exercise stale inputs, duplicate intents, disconnects, clock jumps, simulator rejection, and stop/restart. Preserve missed opportunities and skipped signals. |
| C. Venue testnet | Use isolated testnet accounts and credentials on a supported venue. Run a small functional test matrix under a signed test plan. | Demonstrate order, cancel, rejection, partial-fill handling where supported, uncertain sends, recovery by client ID, exposure reconciliation, credential rotation and dashboard-down kill. Require zero unexplained differences at completion. Testnet validates protocol and controls. Its liquidity and returns do not establish mainnet expectancy. Missing suitable venue testnet coverage blocks this phase until the owner approves a separate plan with audited equivalent evidence and explicitly addresses the residual gap. |
| D. Tiny mainnet | One approved strategy, instrument and account, with an expiring authorization and hard order, position, daily-loss and rate caps. Start with immediate execution semantics approved for that venue. | Before entry, approve numeric caps including maximum collateral at risk and reconcile a verified opening equity and transfer baseline. Drill the kill switch, verify permissions and audit access. Before scaling, require fresh net results, sufficient observations, acceptable drift and drawdown, and no unexplained orders, positions, settlements or funding over the declared window. |
| E. Scale | Increase one approved limit at a time in bounded increments. Require a new owner approval for each increment. | Repeat reconciliation, drift, cost, uncertainty and drawdown checks at each size. Include depth stress and a drill for stopping at the higher exposure. Breaches stop entries and require explicit recovery before returning to the last approved size. |

Inspected history stays inspected. Keep failed and unavailable trials in the
append-only record. A changed strategy, engine or assumptions require a new
declaration and new prospective evidence. Mechanism studies keep their own
gates and collateral boundaries.

## Venue order

**1. Hyperliquid.** Start with native BTC perpetuals on the default venue.
Existing replay, response parsing and the documented testnet preflight provide
a narrow starting point. Leverage, liquidation and funding require fresh native
account state, segregated collateral, a verified daily baseline and coverage
for all positions and orders on the account. Evaluate wider instrument scope
only in a separately approved rollout.

**2. Polymarket.** Consider verified BTC/ETH/SOL up/down contracts only, initially
one approved single-leg contract family. Bind each token to its condition,
resolution source, time window and payoff. Reconcile open orders, matches and
final settlement separately. Executable depth and nonlinear fees can erase
apparent edges. Geographic eligibility must be established and rechecked.
Unknown or blocked eligibility, including HTTP 451, stops live access. The
independently verified reader and suitable test stage are prerequisites.
Separate legs are non-atomic and pending legs consume capacity. Keep collateral,
journals and credentials separate from the perpetual venue.

**3. EVM MEV.** The [per-chain scope ADR](mev-execution-scope.md) defines
the separate EVM boundary and its paper and unsigned shadow ceiling. Apply
these gates per chain and strategy, substituting chain-specific inclusion,
finality and recovery evidence for exchange order evidence.

**Deferred AMMs and pAMMs outside this EVM scope.** Transaction signing, custody
permissions, inclusion and finality, and pool-specific slippage need their own
design, tests and owner decision. Solana memecoin work remains read-only and
paper.

## Execution and operator boundaries

Run execution in a dedicated container and private network, with a restricted
identity, venue-specific egress, and a private durable journal per venue,
network and account. Enforce one active writer and one dedicated API wallet per
account, including across hosts and restores. The research stack, strategy
sandbox and dashboard have no signing libraries, keys, journal mount or
route to a submit endpoint. Public feeds remain independent of execution.

The strategy emits declarative intents to a bounded queue. Each intent carries
a unique identity, strategy and release hash, venue and instrument binding,
direction, exact quantity and limit, decision timestamp, expiry and input
provenance. Where applicable it carries reduce-only intent. A scoped producer
identity can write only strategy intents. The executor pulls them, rejects
duplicates, unknown fields, wrong versions and expired intents, and independently
checks book, account, time, policy and risk. It assigns and persists a client ID
and exact order before consuming a single-use permit. Backpressure or queue
failure drops expired work and stops new entries if freshness is uncertain.
The journal and private control path remain authoritative for execution state.

Publish a sanitized, timestamped projection of positions, orders, PnL, and
reconciliation age through a read-only channel. Mark stale or incomplete views.
If controls are added, a separate private control service accepts only arm,
disarm and kill commands. The dashboard can present those actions through the
control service. Arming is scoped, temporary and requires a valid owner approval;
disarm pauses entries and cancels outstanding orders under the approved policy.
A killed account has a durable latch and requires explicit recovery.

Before exposing any live controls, require individual operator login,
phishing-resistant MFA, role- and account-scoped authorization, short sessions
and transport encryption. Require fresh step-up and explicit confirmation for
each action, including the target account, mode and effect. Bind a short-lived,
single-use confirmation to that action and account and enforce it on the server.
Audit identity, timestamp, reason, target, policy version, confirmation and
result in an append-only sink. A restricted local operator command with
independent authentication and explicit target confirmation must kill even
with the dashboard or its identity service down. Test that path periodically.

## Risk, reconciliation and custody

- Preflight every submission against the tighter strategy and account limits.
  Cap order size, position, gross exposure, open and uncertain orders, and
  request and order rates. Reserve capacity for cancellation and recovery.
  Count pending exposure conservatively across strategies. Use exact decimal
  or integer ticks and lots, and verify exact SDK conversion where relevant.
- Enforce a transfer-adjusted UTC daily-loss limit based on attested opening
  equity and complete account evidence. Count fees, funding and mark-to-market
  effects once. Missing or stale book, account, clock or baseline data stops
  entries. Use exchange timestamps, monotonic freshness and wall-clock
  divergence checks. A stale snapshot cannot authorize a reduce-only exit.
- Timeouts and malformed responses leave an order uncertain. Reconcile by
  client ID against the venue, then refresh account state and compare with
  independently accounted expected exposure. Never resend an uncertain
  order. Reconcile on startup and after actions. Failed reconciliation,
  mismatched state, clock jumps, limit breaches or persistent telemetry loss
  automatically disarm and durably latch the account.
- Kill blocks new exposure immediately, requests cancellation of working orders
  through the isolated operator path, and confirms cancellation via venue
  reconciliation. It can leave filled positions or uncertain orders.
  A separately confirmed exit requires fresh evidence and enforceable
  reduce-only behavior that cannot flip exposure. A venue-enforced safety
  cancellation timer may supplement the local path where verified. If the
  venue is unreachable, keep the latch and escalate through the approved
  incident procedure. Never promise cancellation or flattening without evidence.
  Design halted-state recovery explicitly around the current Rust journal's
  blocked transitions. Preserve the journal and require fresh venue evidence and
  authenticated release before rearming.
- Keep dedicated, least-privilege API wallets with no withdrawal rights.
  Hold keys in an operator-controlled encrypted secret store and inject them
  at runtime as executor-only environment variables. Use separate testnet
  and mainnet identities and separate venue keys. Exclude keys and signed
  payloads from source, images, logs, crash reports, API responses and the
  sandbox. Disable secret-bearing diagnostics. Polymarket remains
  environment-only with no implicit wallet deployment, approvals, bridging or
  transfers, and no SDK convenience method that approves or retries.
- Disarm, reconcile, revoke the old key, provision and verify the replacement,
  then require explicit rearm. Back up encrypted configuration, journal and
  audit records with access controls and integrity checks. Keep encrypted
  custody recovery material separately under owner control. Test restores
  offline and require a fresh venue reconciliation before any restored
  executor can arm. Replace revocable API credentials through the venue.

## Backtest-to-live comparison

Keep each study's frozen delay and causal timestamp rules. For execution
comparisons, simulate taker fills against executable depth at decision time
plus a frozen conservative end-to-end delay calibrated on shadow observations.
Use the limit and available depth at arrival. Apply adverse-price and latency
stress and venue-specific rounding. IOC may partially fill and cancels the
remainder. FOK requires full eligible depth. Missing depth or invalid timing
produces a recorded no-fill. A quote touch supplies no maker fill evidence.
Charge actual fee schedules with dated evidence for historical tiers; model
perpetual funding and binary fees and settlement separately. Keep slippage
relative to a declared reference price and avoid charging spread twice.

Pair intended orders and realized outcomes by frozen version and intent ID,
including rejected and unfilled orders. Compare arrival and acknowledgement
latency, fill ratio, slippage, fees, funding, settlement, realized net PnL and
drawdown at the same horizon. Report sample size, coverage and uncertainty.
Freeze acceptable drift bands and breach action before the phase opens. Halt
on a breach, preserve the observations, and require a new declaration with
fresh evidence for any recalibration used in promotion.

## Owner decisions

| Decision or question | Recommendation |
| --- | --- |
| Which strategy and venue enter paper-forward first? | Use one already-gated native BTC strategy. Keep other strategies separate. |
| What evidence and stop limits will authorize each phase? | Sign the numeric phase plan before collecting evidence. Begin with existing research gates and add latency, coverage and reconciliation bounds. Keep live eligibility false until a separately audited live decision. |
| What custody and access model may be implemented? | Use the isolated executor, dedicated restricted wallets, owner-only arming and either owner or a designated incident operator for kill. Require a dashboard-independent kill drill before testnet graduation. |
| What maximum capital, loss and operating hours may a funded pilot use? | Approve explicit small caps, a short expiry and supervised hours after reviewing venue minimums and recovery capacity. |
| Which jurisdictions and venue terms apply, and is operator and account eligibility confirmed? | Obtain qualified review and recorded eligibility before any live access. Block a venue when evidence is unavailable. |
| What tax records and reporting are required? | Decide with a qualified adviser and define retention and exports before any funded activity. |
| Who may use or operate execution, and who covers outages or incidents? | Keep operation private and owner-controlled. Name a backup kill operator, drill the incident procedure and approve the access list before live controls. |
| What would justify another venue or new transaction-signing scope? | Require a separate ADR, custody and market-structure review, and owner decision. |

## Proposed paper-forward issues

1. **Freeze the first candidate and promotion plan.** Link the gate and complete
   trial ledger. Pin versions, hashes, plan window, cost and uncertainty
   thresholds and owner approval. Reject a missing gate or incomplete plan.
2. **Capture prospective inputs and data-quality evidence.** Use existing
   read-only collection. Record provenance, timestamps, coverage and gaps.
   Replay deterministically without venue writes.
3. **Run the frozen forward simulator and comparisons.** Apply executable-depth
   assumptions, costs and stop criteria. Preserve rejected and no-fill decisions.
   Produce a reproducible net return and drawdown report with uncertainty.
4. **Review and record the paper-forward verdict.** Reconcile trial counts and
   attest whether gates passed. Record any halt or demotion. Ask for explicit
   approval before starting a separate shadow issue.
