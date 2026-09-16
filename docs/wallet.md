# Wallet checks and observed costs

Wallet inspection uses a public address only. The owner requested a replaceable credential slot in the ignored local `state/wallet.json`; public commands never use it to sign:

```json
{"network":"mainnet","address":"YOUR_PUBLIC_0x_ADDRESS","private_key":""}
```

The local file must have mode 0600 when it contains a key. `WalletConfig` omits the key from its representation. Never copy this file to reports, issues or source control. A key already disclosed in chat should be retired. A dedicated test wallet still controls real funds. Replacing this slot does not enable a live runner; signing remains an explicit library operation using an environment credential.

The loader rejects symlinks, directories and named pipes. It checks the opened file descriptor and reads at most 4,097 bytes before applying the 4,096-byte limit. Tests use synthetic credentials only. The execution factory consumes `HYPERLIQUID_PRIVATE_KEY`; `.env` files are not loaded automatically, and network/account arguments must be supplied explicitly to the factory.

`wallet-status` reports native perpetual account value separately from spot balances, the account mode, account-specific maker/taker rates and open-order count. A spot USDC balance is not the native perpetual margin balance in default account mode. These are read-only requests.

`wallet-costs` reads fills and funding for an explicit window. Positive fees are paid; negative fees are rebates. Funding is reported with positive USDC received. Hyperliquid's fill `fee` already includes an optional `builderFee`; adding both would double-count it. Gross closed P&L less fees plus funding is a realized accounting subtotal. It is not a full account equity return if open positions or balance transfers exist.

Only the most recent 10,000 fills are exposed by this endpoint. The report flags this retention limit and never certifies complete lifetime coverage. It refuses an ambiguous saturated time bucket. A report with no fills does not establish execution costs.

Slippage and spread cost require the decision-time quote and matched fills; they cannot be recovered from a fill fee alone. Deposits, withdrawals, transfers, liquidation penalties and non-USDC collateral also require separate reconciliation. No current report can certify that every possible fee has been measured.

## Manual cost check

First resolve any exposed key and verify the funded account and margin location in Hyperliquid. After research and forward observation, any real-money trade must be initiated by the operator. Record the intended quantity, decision timestamp and bid/ask. Use an explicit small limit order, then reconcile partial fills, cancellations and the final position. Close only the filled size with reduce-only and verify the account is flat. Retrieve fill fees and any funding payments over the full interval with `wallet-costs`.

This application has no live-trading CLI or automatic funded-wallet loop. Its public-data commands never sign requests or transfer funds.

Sources: [account and fills API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint), [fees](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees).
