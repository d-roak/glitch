# Solana memecoin claim replication

## Scope

The owner extended research to newly launched Solana memecoins on
2026-12-07. Use read-only public data and offline paper simulation. All live
eligibility flags stay `false`. This venue has no wallet access, keys, signing,
swap or transaction building, RPC write methods, or execution. Use Rust for the
core under ADR #161 and Python for strategy testing.

## Claim under test

The social-media claim recorded in [issue #404](https://github.com/d-roak/glitch/issues/404)
says a scanner with signal context, a rug check, equity-scaled sizing, a 1.9%
slippage cap, and a full decision log turned $126.90 into $9,358.10 overnight.
Reported equity was $126.90 → $318.45 → $2,140.60 → $7,892.35 → $9,358.10,
with 82 setups, 17 filtered, 8 passed, 57 trades, 41 wins, and 19 losses.
The reported entry was a breakout above the one-hour high with verified
liquidity-lock details. The reported exit was at target or after volume fell 60%.

- **Counts.** 41 wins plus 19 losses imply 60 outcomes, three more than the 57
  reported trades. The setup and trade counts also lack a documented mapping.
- **Pool depth.** The reported terminal equity is about 74× starting equity.
  As size scales with equity, shallow pools may exceed the 1.9% slippage cap
  on entry or lack sufficient depth to exit at the reported price.
- **Lock evidence.** A lock needs verifiable pool-specific evidence before
  entry, including coverage and expiry. A later lock or an unverified label
  cannot establish that the liquidity was locked at the breakout.
- **Competition.** Bundle ordering, priority fees, tips, latency, and failed
  inclusion can change prices and fill rates. Quote touches and another
  trader's observed fills cannot establish paper fills.

Rebuild the rules independently. Do not run code or binaries from the post.
Document any assumptions needed to turn ambiguous rules into a test.

## Data and evidence

- Use public read-only Solana RPC for historical ledger, mint and pool state,
  and lock evidence. Public DEX or indexer archives can supply pool discovery,
  swap history, and liquidity observations. Paid data requires owner approval.
- Set a request-attempt budget before collection, honor source rate limits,
  and stop the run on the first HTTP 429 or budget exhaustion. Archive the
  source, query and time bounds, receipt times, gaps, and stop reason. Replay
  offline from pinned inputs.
- Identify assets by mint and pools by address. Keep dead, rugged, vanished,
  and illiquid tokens in the launch census. Record missing or censored
  histories, reject unknown or stale inputs, and preserve the rejection reasons.
- Freeze the universe definition, candidate rules, sizing, thresholds, and
  costs before evaluation. Use only evidence available at decision time.
  Split chronologically, keep a sealed holdout, and preserve every trial.
  Compare against random entry on the same universe and first-candle
  buy-and-hold using the same cost and fill assumptions.
- Model both legs against contemporaneous depth after the declared delay.
  Account for price impact, slippage, pool fees, network fees, priority fees,
  and applicable bundle tips explicitly, including failed-attempt costs when
  modeled. Record unavailable costs and depth and disclose inclusion assumptions.
  Missing evidence does not justify a zero cost or a fill at the quote.

## Replication report

Report the analysed, filtered, passed, and paper-executed setup counts, with
definitions and a reconciliation across stages. Count simulated trades
separately and map repeat trades back to their setups. List rejection and
non-fill reasons with counts. Preserve unresolved positions and missing
outcomes separately from closed trades.

Provide wins, losses, and breakevens for closed trades net of modeled costs.
State the win-rate denominator and give the timestamped equity path from
starting capital through terminal equity, with open or unpriceable exposure
identified. Include cost and depth assumptions, coverage gaps, baseline and
holdout results, uncertainty, and drawdown. Label every fill as simulated.
A historical replication alone cannot establish profitability. That requires
new prospective evidence.
