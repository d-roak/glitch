# Native mark-price clamp proxy

The offline Python research technique
`hyperliquid.native_mark_clamp.oracle_px_proxy@1` implements the formula
provided in issue #227. The underlying reverse-engineering notes have yet to
be independently checked for this implementation.

For a positive external-perp reference price `P` and an explicit per-asset
clamp fraction `f`, the lower bound is `(1 - min(f, 0.9)) * P` and the upper
bound is `(1 + f) * P`. Nonnegative inputs make both products nonnegative.
Only the downside fraction saturates. The implementation rounds both bounds
to a caller-supplied number of price decimals, using half-even ties as a
research convention. The node's price scale and tie behavior still need
verification. Zero references and other oracle kinds have no band. An absent
or null fraction leaves the band's applicability unknown because the
protocol default is unknown.

`parse_native_snapshot` accepts a normalized object with `dex` set to the
empty string for native markets, an unqualified `asset`, decimal strings
`oraclePx` and `markPx`, integer `priceDecimals`, and an optional decimal
string or null `fundingClamp`. The caller must join the explicit native
override for the same asset and observation time. Feed collection and that
join are outside this module. The proxy models the external-perp case for
eligible native inputs. Native identity alone does not establish a market’s
oracle kind, so the caller must establish applicability.

`diagnose_snapshot` substitutes `oraclePx` for the external-perp reference
price. The true reference comes from `externalPerpPxs` in oracle submissions
and has not been established as a directly queryable public field. The
diagnostic reports signed mark-minus-oracle basis, signed distance outside
the proxy band (zero inside), and observed equality with either proxy bound.
Equality measures a proxy touch. Actual clamp activation also depends on
the unobserved candidate mark. An observed mark outside the proxy band
counts against the proxy assumption, subject to input alignment and rounding.

## Remaining research

Verify the formula, units, and rounding against the source review. Collect
and archive native overrides and matched public snapshots with provenance.
Freeze the study window, coverage rules, and causal prediction definition
before scoring. Compare against oracle and previous-mark baselines on a
sealed chronological holdout and keep all trials in the study ledger.
Report per-asset touch and containment counts with eligible sample sizes.
Funding and liquidation precursor validation requires its own prospective
evidence. A public multi-venue reference reconstruction could cross-check
the proxy in a later study.
