# EVM quote sampling

In feeds mock mode, `GET /api/connectors/evm/mock-quotes` returns the
`MOCK DATA` ETH/USDC fixture. ETH means WETH in the EVM calls. The response
uses the existing feeds HTTP access checks. The route is available only in
mock mode and accepts no URL, contract, ABI or size parameters.

Two synthetic pAMMs each provide three exact-input samples per direction.
A comparison reads the chain ID and block once, uses the block timestamp as
source time, and pins every simulation to that block number. The fixture
exercises the same JSON-RPC envelope and ABI parser as the sampler. A height
pin alone does not disambiguate chain reorganizations on a real RPC.

The first supported shape is
[`IQuoterV2.quoteExactInputSingle`](https://github.com/Uniswap/v3-periphery/blob/main/contracts/interfaces/IQuoterV2.sol).
The ABI shape is a calling convention for the configured contract. It
provides no evidence that the underlying venue uses a Uniswap curve.
A quote returns the simulated token output and quoter-reported gas units as
hex quantities. The input is a decimal string in raw token units. Configured
fee pips (millionths) label the ABI parameter. They are not independent
evidence of the fee charged, and the sampler does not deduct them again.
Quoter gas units do not include a gas price or establish full transaction cost.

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
or confirm the simulated quotes.

The next steps are a bounded HTTPS transport with public-address validation,
operator configuration and registry integration, live swap-log collection,
gas-cost accounting, and shared market API/dashboard wiring. Public AMM
work needs exact tick traversal and reference tests for concentrated
liquidity before v2 constant-product support. Hooks and other curves have no
implementation here. Solana would need its own read transport, slot and
commitment semantics, program-specific account and simulation decoders, and
separate fee accounting.
