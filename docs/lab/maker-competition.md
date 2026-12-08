# Maker competition sensitivity

Use this offline diagnostic for a frozen set of independent resting-order
episodes. It reports conservative net profit and hypothetical fill counts for
each strategy at zero, half and full declared intensity. It does not update
existing study declarations, confer evidence of profitability, or change any
taker path, including Solana pool latency and impact.

## Declare the input

Use the [synthetic example](../../crates/glitch-engine/tests/fixtures/maker-competition-v1.json)
as the JSON schema reference. Freeze the exact file before evaluation. The report
records its SHA-256, the model parameters and engine ID `maker-competition-v1`.

- Give each strategy an ID and a quote unit. Give each independent opportunity a
  stable ID within its strategy. An empty opportunity list records a strategy
  with no fills and zero profit.
- Supply elapsed milliseconds from the modeled order resting at the touch to
  the eligible aggressor trade, pre-existing lots ahead at that price,
  aggressor lots that would reach that queue, and the strategy's order lots.
  A quote touch without eligible traded volume supplies zero aggressor lots.
  Use only causal inputs for order placement and queue assumptions, and keep
  future trade volume and episode outcomes as evaluation inputs.
- Include only episodes where a synthetic order could legally improve the
  resting price by one tick on the same side. For buys it bids one tick higher;
  for sells it asks one tick lower. The engine models this as priority over the
  full existing queue. The input producer must validate the venue's price
  limits and allocate the eligible aggressor volume without reusing prints or
  assuming extra fills at the improved tick.
- Supply exact signed net P&L as a decimal string, including all episode costs,
  and the total modeled fill count for the episode if its opening order fills.
  For example, an entry and exit can count as two fills, and an entry followed
  by binary settlement can count as one. Prices, closing behavior, costs and
  collateral remain the input producer's responsibility.

## Evaluate

```sh
cargo run --locked -p glitch-lab -- maker-competition INPUT.json > report.json
cargo run --locked -p glitch-lab -- maker-competition INPUT.json --html > report.html
cargo run --locked -p glitch-lab -- serve REGISTRY --maker-competition INPUT.json
```

Open **Maker competition** on the viewer index. The CLI and viewer evaluate the
same input. Keep the declaration and report with the research record.

The model allows one synthetic competitor per opportunity. Its probability of
arriving before the aggressor trade is
`min(1, arrival_rate_ppm_per_second × rested_ms / 1,000,000,000)` times the
effective intensity as a fraction of 10,000 bps. This is a capped linear
sensitivity assumption. The seeded SHA-256 draw is keyed by engine ID, seed,
strategy ID and opportunity ID and is shared across the three scenarios.
If the competitor arrives, its declared lots go ahead of the historical queue.
The episode fills in the model only when eligible aggressor volume covers the
queue and all its opening lots. Partial fills and competitor cancellations are
outside this model.

Blocking a winner reduces reported profit. Blocking a loser removes its fills
but retains its loss in the reported profit as a **blocked loss reserve**.
This conservative accounting makes profit nonincreasing even when replaying
only the surviving fills would have avoided losses. To recover the hypothetical
PnL of surviving episodes, add the reserve to reported profit. The optional
`require_positive_at_full_stress` gate requires strictly positive conservative
profit at 1x. The JSON gate result is null when disabled. A failed gate still
produces a successful report command and retains every scenario.

This diagnostic cannot re-simulate inventory, later decisions, or a changing
order book. Existing venue paper runners do not build episode inputs
automatically. Live eligibility is always false.
