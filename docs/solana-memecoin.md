# Solana memecoin paper research

## Scope

The owner extended research to newly launched Solana memecoins on
2026-12-07. glitch uses read-only public data and runs paper studies offline.
All live eligibility flags stay `false`. This venue has no wallet access,
keys, signing, swap or transaction building, RPC write methods, or live
execution. Any move to live execution requires a separate owner decision and
audit. The pipeline uses only the glitch crates below, with Rust for the core
and Python for strategy testing under ADR #161. External bots, trading
frameworks, signal providers, copied strategy code, and new third-party
trading SDKs are outside scope.

## Pipeline

| Stage | Responsibility |
| --- | --- |
| Scanner | `glitch-collect` collects bounded public launch and pool observations. `glitch-data` validates source timestamps and identifies assets by mint and pools by address. |
| Signal | Python strategy tests through `glitch-py` evaluate declared features and rules against observations available by the decision time. |
| Safety gate | `glitch-risk` applies declared eligibility and exposure rules to validated data. Missing, stale, or unverifiable safety inputs produce explicit rejections. |
| Sizing | `glitch-num` provides exact arithmetic. `glitch-risk` checks proposed size against paper equity, exposure limits, available pool depth, and the declared slippage cap. |
| Paper executor | `glitch-engine` simulates entry and exit offline using archived pool data, a declared delay, and explicit cost and fill assumptions. |
| Decision log | `glitch-store` retains immutable inputs and append-only evidence. `glitch-lab` pins the study declaration, runs the evaluation, and reports decisions, rejections, and simulated outcomes. |

## Public data and limits

- [Public Solana mainnet RPC](https://solana.com/developers/docs/references/clusters#mainnet-rate-limits)
  can supply read-only ledger, mint, and pool evidence where the node retains
  it. The published limits include 100 requests per 10 seconds per IP and
  40 per 10 seconds per IP for a single RPC method. Limits can change.
  Check the required slot range and method coverage before relying on it.
- Public DEX and indexer reads can supplement discovery and pool evidence.
  For example, [DEX Screener's API](https://docs.dexscreener.com/api/reference)
  lists 300 requests per minute for pair lookup and search. Treat current
  snapshots as discovery evidence. Historical coverage and completeness of
  the launch census require separate verification.
- Use only free, public, read-only data unless the owner approves paid data.
  Record each source's effective limits and a request-attempt budget before
  collection. Honor those limits and stop the run on the first HTTP 429 or
  budget exhaustion. Record the stop reason and any resulting coverage gaps.

## Evidence rules

- Archive sources, query bounds, slots or event times, receipt times, and
  coverage gaps. Replay offline from pinned inputs and retain the evidence
  behind each decision.
- Keep dead, rugged, vanished, and illiquid tokens in the launch census.
  Record missing or censored histories and reject unknown or stale inputs.
  When a gate uses liquidity locks, require pool-specific evidence of lock
  coverage and expiry that was available by decision time.
- Freeze the universe definition, candidate rules, sizing, thresholds, and
  cost assumptions before evaluation. Use chronological splits, keep the
  holdout sealed, and retain every trial. Compare to declared baselines on
  the same universe with the same cost and fill assumptions.
- Model both legs against contemporaneous pool depth after the declared
  delay. A quote alone never establishes a fill. Include price impact,
  slippage, pool fees, network fees, and any modeled priority fees or tips.
  Disclose missing cost data and assumptions about inclusion, competition,
  and failed attempts. Reject fills when the available evidence cannot
  support them under the declared model.

## Study report

Report the analysed, filtered, passed, and paper-executed setup counts.
Define the stage denominators and reconcile the counts. Count simulated
trades separately and map them back to setups. Record rejection and non-fill
reasons with counts and keep unresolved outcomes visible.

Report net wins, losses, breakevens, and the win-rate denominator for closed
trades. Show timestamped equity, drawdown, and open or unpriceable exposure.
Include coverage gaps, costs, fill assumptions, baseline and holdout results,
and uncertainty. Label fills as simulated and keep live eligibility
`false`. Require prospective evidence before making a profitability inference
beyond the historical sample.

## DEX Screener pool snapshot capture

Run from the repository root with a new output directory under `datasets/`.
Supply one to three distinct, already identified Solana pool addresses and a
request-attempt budget. A full grid needs 288 attempts per pool.

```sh
cargo run --locked -p glitch-collect --bin capture-solana-pools -- \
  datasets/solana-pools 288 POOL_ADDRESS
```

The collector schedules one lookup per pool in each five-minute slot for 24
hours from capture start. It records DEX Screener's reported rolling volume,
USD liquidity and base/quote liquidity quantities in the original response.
These quantities are indexer observations. On-chain reserves require separate
verification. Keep snapshots and the manifest together in a private archive.
Each response entry records the exact URL, start and receipt times, HTTP status,
byte count and SHA-256. A null or empty pair list or HTTP 404 records provider
absence. It does not establish a rug, on-chain closure or permanent delisting.
Each pool remains on the schedule even after absence or zero liquidity. Other
coverage gaps are recorded with their slot and reason. A stopped manifest and
its last recorded slot expose a censored tail. An interrupted process can
leave an in-progress archive. Use a new directory for the next run.

Provider terms and limits reviewed on 2026-12-07:

- [DEX Screener API reference](https://docs.dexscreener.com/api/reference)
  lists 300 pair lookups per minute. The shared transport uses a separate
  on-disk pacing state for DEX Screener, caps admission at 240 attempts in
  60 seconds and applies Retry-After on HTTP 429. Each run stops on the first
  HTTP 429, HTTP 451 or attempted admission after its budget is exhausted.
  [DEX Screener API terms](https://docs.dexscreener.com/api/api-terms-and-conditions)
  restrict unauthorized third-party provision and competing services.
- [GeckoTerminal OpenAPI](https://api.geckoterminal.com/docs/index.html) lists
  new-pool and minute OHLCV endpoints.
  [CoinGecko support](https://support.coingecko.com/articles/6867086195-does-geckoterminal-have-an-api)
  lists 30 calls per minute for the public beta API. Free keyless limits can
  vary. [GeckoTerminal's terms](https://www.geckoterminal.com/terms-conditions)
  link to the [CoinGecko API terms](https://www.coingecko.com/en/api_terms),
  which call for strong encryption on stored data and deletion when access
  ends. [CoinGecko's retention guidance](https://support.coingecko.com/articles/1043089972-what-are-the-differences-between-commercial-and-custom-licenses)
  describes caching and storage in the context of an active paid subscription.
  GeckoTerminal collection and durable retention require a confirmed permitted
  data source and an owner decision about the storage model.

To seed a new 24-hour capture from the latest Solana token profiles:

```sh
cargo run --locked -p glitch-collect --bin capture-solana-pools -- \
  datasets/solana-discovered 866 --discover
```

The binary samples the latest profiles once, looks up the first 30 distinct
Solana mints in provider order, and selects up to three pools. It ranks
matching pools by reported creation time within the previous 24 hours, with
address as the tie-breaker. Missing and future creation times are excluded.
The profile feed covers a provider-selected subset of launches. The selected
cohort is frozen for the capture, including pools that later disappear. The
archive retains both discovery responses. Discovery with no eligible pools
stops and records the reason.

The maximum budget includes two discovery attempts and 864 snapshot attempts.
The profile request reserves four units in the same 240-unit pacing window
for a maximum of 60 profile attempts per minute across cooperating processes.
See [DEX Screener API reference](https://docs.dexscreener.com/api/reference).
[solana-pools.service](solana-pools.service) is an operator template for a
single run. Use the same local account and pacing state for all collectors
sharing this allowance. Use a fresh archive path for each run.

One-minute candles and verified on-chain reserve amounts remain open. The
replay inputs for tests are synthetic and use documented response shapes.

## Token-safety observations

Use `glitch_collect::solana::SolanaRecorder` with an operator-selected free
public HTTPS RPC origin and an attempt interval based on its limits. Confirm
that the provider serves `getTokenLargestAccounts`: Solana's own public
cluster endpoints document a 429 for that method. See the [RPC method reference](https://solana.com/docs/rpc/http/gettokenlargestaccounts).
The recorder requests
finalized account bytes, token supply, and ranked token accounts. It appends
JSONL records with the endpoint, request (including mint), receipt time, and
response text. Preserve partial archives and the returned stop reason. Use one
recorder and budget scope for the entire run.

Replay one mint's three request-bound responses with
`glitch_data::solana::token_safety`. The caller verifies the pool vault
address against pool evidence and supplies the declared maximum slot span.
Check archive receipt times and the last reported slot for freshness at each
decision. The concentration numerator sums raw balances of the highest ranked
token accounts after skipping the selected pool vault. The denominator is raw
total mint supply. Multiple accounts may belong to one holder. Unsupported
mint extensions, mismatched supply, and malformed or incomplete evidence
produce errors. Transfer-fee and transfer-hook indicators describe extension
presence, including configurations that currently charge zero or have no
active hook.

### Pool-specific LP supply replay

For Raydium CPMM mainnet, archive a single finalized `getMultipleAccounts`
response for the pool and its LP mint, in that order. Record the HTTPS
endpoint, request, request start and receipt times in milliseconds, and
verbatim response text. The [archived SOL/USDC fixture](../crates/glitch-data/tests/fixtures/solana/raydium-cpmm.json)
shows the format. Requests use JSON-RPC ID 1 and base64 encoding. The offline
`glitch_data::solana::cpmm_lp_supply` function checks that the pool state owns
the mapping to the requested LP mint and contains the selected token. It
rejects malformed, unsupported, or inconsistent account data. Check the
returned slot and receipt time against the declared decision-time bounds
before using the result.

The pool denominator comes from [Raydium CPMM PoolState](https://github.com/raydium-io/raydium-cp-swap/blob/master/programs/cp-swap/src/states/pool.rs).
The denominator minus outstanding SPL mint supply is reported in raw LP
units as unissued or burned. Raydium's
[initializer](https://github.com/raydium-io/raydium-cp-swap/blob/master/programs/cp-swap/src/instructions/initialize.rs)
includes LP units in the denominator that were never minted, and a standard
[withdrawal](https://github.com/raydium-io/raydium-cp-swap/blob/master/programs/cp-swap/src/instructions/withdraw.rs)
decreases both supplies. The difference alone cannot establish burn
transactions, escrow coverage or expiry. Locker accounts and other pool
programs remain unsupported. LP status remains unknown and ineligible for a
safety-gate pass. Live eligibility remains false.

### Keyless RPC verification

On 2026-12-07, four keyless mainnet candidates were probed using one finalized
`getTokenLargestAccounts` request for the USDC mint per endpoint. There were
no retries and no HTTP 429 responses. The probe budget was four attempts,
with at most one attempt per endpoint. Neither this run nor the official
Solana public-cluster method documentation established a usable keyless
provider for holder ranking.

| Endpoint | Observed method result | Published limits or access |
| --- | --- | --- |
| [dRPC](https://drpc.org/docs/howitworks/ratelimiting) | HTTP 400, JSON-RPC code 35, Solana unavailable on the free endpoint | dRPC documents 25 requests/s under normal free-tier load generally. The Solana probe was refused. |
| [PublicNode](https://solana.publicnode.com/) | HTTP 403, JSON-RPC code -32602, request blocked | Keyless mainnet. No numeric HTTPS limit confirmed. A separate two-attempt pool evidence capture succeeded. |
| [MagicBlock](https://rpc.magicblock.app/mainnet) | HTTP 403, access restricted | No numeric limit confirmed for the probed path. |
| [RpcNode](https://rpcnode.dev/public-nodes) | HTTP 403, JSON-RPC code -32601, method unavailable on the public endpoint | 5 requests/s per IP. |

Keep holder-ranking collection disabled until a provider is confirmed. For
a new provider preflight, declare a three-attempt budget for one mint, one
attempt for each recorder method, and stop on the first HTTP 429 or budget
exhaustion. Use an interval within the provider's published limits and
never exceed the shared Solana recorder cap of 40 attempts in 60 seconds.
Confirm all three responses before budgeting a larger run.

## Offline delayed-fill replay

The single-leg executor can replay predeclared paper actions at a grid of
decision-to-fill delays. The JSON input binds one pool and contains actions,
the delay grid in milliseconds, a maximum receipt wait, decimal cost
assumptions and chronological reserve observations. The committed
[synthetic replay fixture](../crates/glitch-lab/tests/fixtures/solana-fills.json)
shows the schema. Pass an existing private directory for artifacts.

```sh
cargo run --locked --offline -p glitch-lab -- solana-fills \
  crates/glitch-lab/tests/fixtures/solana-fills.json /path/to/artifacts
```

The command prints the SHA-256 of a deterministic JSON report in the
artifact store. The report links to the original input by SHA-256. Each row
identifies an input action and delay and records the simulated fill or
rejection reason. Repeating the run with the same input produces the same
digest. Each action and delay is an independent counterfactual, with no
inventory or cash carried between rows.

Production-quality research input requires a verified constant-product pool
and timestamped reserves in its base and quote units, with times recorded in
Unix milliseconds. The caller must establish that provenance. Use null
reserves for an explicit gap. The first receipt at or after the scheduled
fill decides the result within the declared wait, and the reserve observation
must also come from at or after the scheduled fill. A later receipt cannot
rescue a rejected attempt.

The evaluator rounds DEX fees up in the input asset and rounds constant-product
output down to the output asset's precision. It checks the resulting price
impact against a fee-adjusted spot quote and charges fixed network, priority and
tip costs in quote units on fills. The caller must freeze any conversion of
those costs to quote units before evaluation. The model represents successful
fills and rejects and does not model paid failed transactions.

The synthetic fixture verifies arithmetic and replay only. A complete breakout
study still needs verified archive normalization and LP safety evidence,
scanner and signal declarations, portfolio sizing and exits, and a setup-level
decision log. Live eligibility remains false.

## Frozen breakout study 001

The [frozen trial plan](experiments/solana-new-pair-001-trial-plan.toml)
registers a single breakout candidate and two controls, three fill delays
and two cost cases, in separate research and reserved holdout splits. The
first 14 complete UTC days are research and the following seven are reserved
for the holdout. A one-day snapshot capture cannot supply that split.

The [preflight ledger](experiments/solana-new-pair-001-ledger.md) retains
all 36 planned outcomes as unavailable. Evaluation still needs a qualifying
forward archive, verified minute candles and reserves, pool-bound LP safety
evidence, and an integrated causal scanner and paper portfolio evaluator.
The study has no measured net edge. Only the owner may unseal bound holdout
data, and a profitability claim requires new prospective evidence.
