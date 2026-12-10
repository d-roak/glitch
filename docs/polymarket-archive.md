# Polymarket research archive v1

`glitch_data::pm_archive::load(payload, manifest, pinned_manifest_sha256)` reads two explicit
local JSON files. Pin the manifest hash in the study declaration before evaluation. The
manifest identifies the exact normalized payload by byte count and SHA-256. The loader
verifies the bytes it decodes and exposes the validated archive through shared references.
Store the original bytes with the study. A correction produces a new hash and a new input.
The files are capped at 1 MiB and 64 MiB respectively. Partition larger inputs into
independently pinned archives, retaining the coverage and all regime labels for each.
Use half-open windows and UTC Unix milliseconds. Every object rejects unknown and duplicate
keys. Arrays named below are required even when empty.

## Manifest

| Field | Authoritative source |
| --- | --- |
| `schema_version` | Normalized format version, currently 1. |
| `source_url`, `licence`, `retrieved_on` | Archive catalog or recorder documentation, licence declaration, and retrieval log. Use an HTTPS source URL and a UTC date in YYYY-MM-DD. Record unknown licence as `unavailable`. |
| `byte_count`, `sha256` | Exact normalized payload bytes and their lowercase SHA-256. The caller separately pins the manifest hash. |
| `coverage.start_ms`, `coverage.end_ms` | Archive inventory or recorder bounds. Coverage describes the window and can contain gaps. |
| `regimes[].id`, `regimes[].window` | Adapter-assigned unique label and the archive interval supported by dated regime evidence. Windows are ordered by start and must collectively cover the manifest window. Windows may overlap when distinct contract rules coexist. |
| `regimes[].twap` | Oracle-rule documentation and capture logs. Use `pre_twap`, `unavailable`, or `prospective`. |
| `regimes[].tag.kind` | `documented` for dated contract evidence, `unavailable` for historical coverage without it. |
| `tag.fee_rate`, `fee_exponent`, `maker_fee_rate`, `rebate_schedule_id` | Contract fee metadata and the dated maker fee and rebate schedule. |
| `tag.settlement_rule`, `up_inclusive` | Official oracle and tie rule for the condition. |
| `tag.taker_delay_ms`, `exchange_generation`, `effective_from_ms` | Dated exchange documentation and condition-specific activation evidence. |
| `tag.source_urls`, `retrieved_on`, `evidence` | HTTPS records, retrieval date, and description of the supporting evidence as in #62. |
| `book_resolution` | Recorder or archive cadence. Use `event`, `coarse` (including hourly samples), or `unavailable`. Coarse samples cannot support delay studies. |
| `known_gaps` | `{"kind":"documented","windows":[...]}` from coverage logs, or `{"kind":"unavailable"}` when gap inventory is missing. Each window has `start_ms` and `end_ms`. |

`mixed_regimes()` flags multiple regime IDs even if the corresponding records have gaps or
one window has no rows. Call `require_pooling` before pooling the archive's full coverage.
The declaration contains exactly the coverage IDs in `regimes` and includes the
`"regime"` covariate for a mixed archive. A declaration accepts the mixture for analysis.
It cannot supply missing fee, oracle, timing, or trade evidence. The study is responsible
for declaring and enforcing its covariates across multiple archive files.

## Payload

| Record and fields | Authoritative source |
| --- | --- |
| `contracts[].condition_id`, `up_token`, `down_token`, `asset`, `interval_seconds`, `start_ms`, `end_ms` | Condition and outcome-token metadata and official contract schedule. |
| `contracts[].strike`, `strike_source`, `oracle`, `twap_seconds`, `up_inclusive`, `rule_hash` | Authoritative condition-specific strike and settlement rules. The hash identifies the exact rule artifact retained by the adapter. Proxy or unavailable strikes fail validation. |
| `contracts[].tick_size`, `min_shares`, `fee_rate`, `fee_exponent`, `regime` | Condition metadata and the matching dated manifest regime. |
| `books[].kind`, `token`, `source_ms`, `received_ms` | Exchange snapshot or recorder gap, verified outcome token, exchange or gap time, and collector receipt when observed. Use explicit null for an unavailable receipt. |
| `books[].sequence`, `bids[].price`, `bids[].size`, `asks[].price`, `asks[].size` | Snapshot-only fields. Use `{"kind":"sequence","value":N}` for a source sequence or `{"kind":"unavailable"}`. Levels describe displayed depth. |
| `fills[].tx_hash`, `log_index`, `block_ms`, `token`, `price`, `size` | Indexed settlement event, block timestamp, condition-bound token and normalized exact fill amounts. |
| `fills[].taker_side`, `maker`, `taker`, `match_kind` | Decoded ground-truth taker leg (`buy` or `sell`), pseudonymous on-chain addresses by role, and execution classification (`direct`, `mint`, `merge`). Addresses do not identify independent people. |
| `outcomes[].condition_id`, `side`, `resolution_ms`, `redemption_ms` | Official condition resolution (`up` or `down`) and observed redemption event if available. Use explicit null when redemption is unavailable. |
| `twap[].asset`, `source_ms`, `value_e18` | Prospective Chainlink TWAP recording. The value is a positive base-10 u128 coefficient encoded as a string at scale 18. |

Prices, sizes, strikes and fee rates use unsigned fixed-point decimal strings and exact Rust
decimal validation. The schema contains no floating-point values, estimators, fee computation,
or trial evaluation. Books and fills must align to the condition tick. Book levels must be
ordered and uncrossed. Sort contracts by (start, condition), books by (source, token, optional
sequence), fills by (block time, transaction hash, log index), outcomes by (resolution,
condition), and TWAP by (source, asset). A missing book sequence sorts before a present
sequence. Gap markers reset sequence validation for their token. Sorting equal-time rows
does not reconstruct the order of information arrival or execution.

Current contract rows pass the Rust market validator for BTC, ETH and SOL 5m, 15m and 4h
Chainlink TWAP or hourly Binance candle rules. The manifest can describe pre-TWAP archives,
missing rule evidence and coarse order books. Earlier payoff definitions that fail the
existing Rust market validator cannot be loaded as contract or token-linked observations.
No source is selected or fetched. The tests use synthetic files. An archived snapshot,
trade, or TWAP value does not establish attainable fills or profitability.

## Local catalog and replay

Use `glitch_lab::catalog::Catalog::register_archive` with the local payload and manifest
paths, expected schema version, and pinned manifest SHA-256. Registration indexes verified
provenance and counts contracts by asset, interval, and settlement rule. Its
`pm-sha256-<manifest hash>` identity binds the payload and coverage together, so two manifests
for identical payload bytes can retain distinct regime evidence. Moving a file does not
change its identity. The first registration keeps its path hints. `open_archive` verifies
both files again before replay.

A run bound to a pre-TWAP archive shows EXPLORATORY with the reason
“archive predates the current settlement/delay regime.” Other v1 local archives also
lack the observation evidence required for PROSPECTIVE. A mixed-regime feed requires
an explicit pooling declaration. A decision-time depth request is unavailable for coarse
books or when no event snapshot has a recorded receipt. This capability check does not
establish usable depth at every decision. The replay feed orders received book snapshots
and gap markers by receipt time, then by the stable token, source time and sequence key.
Unreceived records are counted and omitted. V1 fills and outcomes have source times only.
They remain available for retrospective analysis through the verified archive records.
The v1 schema describes outcome sources but does not carry per-field source attestations.

### Approved archive kinds

None. Source approval is tracked in #65.
