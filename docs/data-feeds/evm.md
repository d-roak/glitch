# EVM quote sampling

In feeds mock mode, `GET /api/connectors/evm/mock-quotes` returns the
`MOCK DATA` ETH/USDC fixture. ETH means WETH in the EVM calls. The response
uses the existing feeds HTTP access checks. The route is available only in
mock mode and accepts no URL, contract, ABI or size parameters.

Two synthetic pAMMs each provide three exact-input samples per direction.
A comparison reads the chain ID and block once, uses the block timestamp as
source time, and pins each simulation to the resolved header hash with EIP-1898
`requireCanonical: true`. Swap logs use that same hash. A missing or malformed
hash stops sampling. Providers that reject the hash selector produce a failed
sample. The fixture exercises the JSON-RPC envelope and ABI parser used by
the sampler.

The first supported shape is
[`IQuoterV2.quoteExactInputSingle`](https://github.com/Uniswap/v3-periphery/blob/main/contracts/interfaces/IQuoterV2.sol).
The ABI shape is a calling convention for the configured contract. It
provides no evidence that the underlying venue uses a Uniswap curve.
A quote returns the simulated token output and quoter-reported gas units as
hex quantities. The input is a decimal string in raw token units. Configured
fee pips (millionths) label the ABI parameter. They are not independent
evidence of the fee charged, and the sampler does not deduct them again.
When the header includes `baseFeePerGas`, the sampler multiplies the quoter's
gas estimate by the block base fee and reports the result in wei. This is the
base-fee component only. Priority fees, router overhead, and chain-specific
charges are unavailable. If the header omits the base fee, the estimate is
unavailable.

A failed sample has a reason and no amount. JSON-RPC error code 3 on a call
is classified as a revert. Other well-formed error codes remain RPC errors.
A transport rate-limit signal stops the ladder and marks its remaining
samples unavailable. These exact-input observations cover only the requested
sizes and do not imply an interpolated curve, executable bid/ask at a
common base size or cumulative depth.

The response also includes one `swap_logs` observation per venue. The first
fixture emits two synthetic swaps in both directions. The second fixture
reports `not_supported` because it has no configured event source. The event
source binds an emitter and token order independently of the quoter. The
allowlisted event layout is the
[Uniswap v3 Swap event ABI](https://github.com/Uniswap/v3-core/blob/main/contracts/interfaces/pool/IUniswapV3PoolEvents.sol).
Sharing this event ABI says nothing about the venue's pricing mechanism.

The log request filters by the pinned header hash, emitter and event topic.
Returned logs must match the block and emitter, be non-removed and have
unique log indices. Observations are sorted by log index. Amounts are positive
decimal strings in raw token units, with direction derived from signed pool
balance deltas. A successful empty block returns an empty list. Malformed or
oversized batches are unavailable. Quote results survive log failures. A rate
limit stops subsequent reads, including logs when it occurred during quoting.
This is one-block fixture coverage. The logs do not establish execution costs
or confirm the simulated quotes. Receipts and separately itemized swap fees
are unavailable from the allowlisted event layout.

## Concentrated-liquidity replay

The same mock route includes a `concentrated_pool` object for a synthetic
ETH/USDC pool. It carries the comparison block and source timestamp. The
fixture supplies predecoded active liquidity, the current Q96 square-root
price and two ordered boundaries in each direction. The replay uses the
directional rounding of [Uniswap v3 swap steps](https://github.com/Uniswap/v3-core/blob/v1.0.0/contracts/libraries/SwapMath.sol)
and applies signed liquidity changes when it crosses a boundary. The amount
and fee tests include [published Uniswap vectors](https://github.com/Uniswap/v3-core/blob/v1.0.0/test/SwapMath.spec.ts).

Each side reports finite exact-input samples and cumulative depth at the
supplied boundaries. Depth and quote amounts are decimal strings in atomic
units of the stated tokens. Input includes the pool fee, and the fee total is
also reported in input-token units. Square-root prices are Q96 values in
token1/token0 order (WETH/USDC in raw units). A sample that needs price data
outside the fixture window returns `tick_window_exhausted`. Gas is
unavailable.

A live v3 adapter still needs pool identity checks and block-pinned
`slot0`, `liquidity`, `tickBitmap` and `ticks` reads, plus TickMath.
Its path must supply every swap-loop target in range, including
uninitialized bitmap-word boundaries, because skipping a step can change
integer rounding. This fixture has no on-chain state coverage.

Further work includes exact on-chain v2 reserves and pricing, bounded HTTPS
transport, operator configuration, live swap logs, gas costs and shared
market API and dashboard integration. Hooks and other curves are outside
this scope. Solana would need its own read transport, slot and commitment
semantics, program-specific account and simulation decoders, and separate
fee accounting.
