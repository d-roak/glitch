# Polymarket archive fill ledger

`glitch_data::pm_archive::fill_ledger::evaluate` accepts a validated local
archive and the bytes and expected SHA-256 of a JSON sidecar. Engine
`pm_fill_ledger_v1` evaluates one verified BTC, ETH or SOL condition per sidecar.
The output binds both hashes and keeps the archive's fill order.

## Input and accounting

The sidecar has five required fields:

| Field | Contents |
| --- | --- |
| `schema_version` | `1` |
| `archive_manifest_sha256` | Digest of the archive manifest |
| `condition_id` | Condition in that archive |
| `movements` | Standalone outcome-token balance events for the condition |
| `prints` | Public prints with supplied one-to-one settlement links or explicit unmatched status |

Each movement supplies `tx_hash`, `log_index`, `block_ms`, a pseudonymous
`address` and a `movement` object. A `split` or `merge` supplies `shares` of
the complete set. A `redeem` supplies the exact burned `up_shares` and
`down_shares` observed after recorded resolution. Standalone movements exclude
settlement operations already represented by fills. Adapters must remove those
operations even when their logs have separate IDs. Event IDs cannot be reused.

Each print supplies `id`, `token`, `shares`, `side` (`buy` or `sell`) and a
`settlement` object. Settlement is either `{"kind":"unmatched"}` or
`{"kind":"matched","tx_hash":"…","log_index":1}`. IDs must be unique and matched
token and size must agree with the archived taker leg. The caller supplies the
matching evidence. The ledger contains no matcher or sign estimator.

The archive adapter must supply one actual taker and one actual maker per
normalized match, with a unique event key and the shares allocated to that
pair. Direct settlement transfers the same token between opposite sides.
Mint settlement credits both buyers with equal quantities of complementary
tokens. Merge settlement debits both sellers on complementary tokens.
Mixed and multi-maker settlements require source-level allocation before entering
this interface. Account output is keyed by pseudonymous address within the
condition and preserves both outcome deltas. One address may occupy both roles
and receive one credit or debit per actual role. Addresses imply no identity,
independence or common ownership. Add these deltas to an independently known
opening balance to reconcile closing balances. Transfers and missing archive
events are outside this calculation. [Dubach, §3 and Appendix A](https://arxiv.org/html/2610.06412v1)

## Descriptive report

Naive leg shares count both order legs. Direct shares count a transfer once.
For each outcome, exchange-equivalent shares add direct transfers and
the smaller of the matched mint and merge quantities within the archive window.
Each complete set supplies one share to each outcome, so total
exchange-equivalent shares are direct shares plus twice the smaller of minted
sets and merged sets. Standalone movements affect inventory only. This adapts
the paper's per-outcome collateral formula to shares because the normalized
archive does not carry exact cash flows for both legs. It does not reproduce
the paper's dollar turnover figures. [Tsang and Yang, §3 and Appendix D](https://arxiv.org/html/2603.03136v3)

The report retains the exact numerator and denominator for each fraction:
agreeing prints over matched prints, agreeing shares over matched shares,
and unmatched prints over all prints. Zero denominator means undefined.
Agreement compares supplied print sides with on-chain taker sides only.
There are no floating-point values, fee estimates or inferred collateral
amounts. This is a fixed descriptive calculation with a synthetic
accounting fixture and no model, variants or parameter grid.
