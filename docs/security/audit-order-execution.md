# Security Audit: API Key Management and CLOB Order Execution

**Date:** 2026-04-01
**Scope:** Polymarket CLOB order execution module — credential handling, signing logic, error paths
**Status:** Complete — no Critical findings; 1 High, 2 Medium, 2 Low

---

## Files Reviewed

| File | Purpose |
|------|---------|
| `execution/polymarket/src/types.rs` | Config and credential structs |
| `execution/polymarket/src/auth.rs` | HMAC-SHA256 L2 header signing |
| `execution/polymarket/src/eip712.rs` | EIP-712 order signing |
| `execution/polymarket/src/client.rs` | `PolymarketBroker` — order placement, cancellation |
| `execution/polymarket/src/heartbeat.rs` | WebSocket heartbeat |
| `execution/polymarket/src/ws.rs` | User WebSocket feed |
| `libs/io/src/config.rs` | App/exec config structs and loader |
| `.env.example` | Secret variable documentation |
| `.gitignore` | Commit protection |

---

## Findings

### HIGH — Debug derives leak credentials if logged

**File:** `execution/polymarket/src/types.rs:3-18`

`ApiCredentials` and `PolymarketConfig` both use `#[derive(Debug)]`. If either struct is
ever printed with `{:?}` (e.g. `dbg!()`, `eprintln!("{:?}", config)`, a `tracing` log at
DEBUG level, or a panic handler) the `private_key`, `api_key`, `secret`, and `passphrase`
fields will appear in plaintext in stdout/log files.

There is no current production callsite doing this, but the risk is latent — one
`tracing::debug!("{:?}", self.config)` in a future code path would silently leak live
credentials.

**Recommendation:** Implement custom `Debug` impls that redact sensitive fields:

```rust
impl std::fmt::Debug for ApiCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiCredentials")
            .field("api_key", &"[REDACTED]")
            .field("secret", &"[REDACTED]")
            .field("passphrase", &"[REDACTED]")
            .finish()
    }
}

impl std::fmt::Debug for PolymarketConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolymarketConfig")
            .field("host", &self.host)
            .field("chain_id", &self.chain_id)
            .field("private_key", &"[REDACTED]")
            .field("credentials", &"[REDACTED]")
            .field("funder", &self.funder)
            .field("signature_type", &self.signature_type)
            .finish()
    }
}
```

---

### MEDIUM — `.expect()` panic on invalid base64 secret (production runtime)

**File:** `execution/polymarket/src/auth.rs:26-27`

```rust
let secret_bytes = BASE64.decode(&creds.secret).expect("invalid base64 secret");
let mut mac = HmacSha256::new_from_slice(&secret_bytes).expect("HMAC key error");
```

Both calls use `.expect()`, which panics and crashes the process. This is on the hot path —
called for every authenticated request. Combined with the `unwrap_or_default()` credential
loading (see below), if `POLY_API_SECRET` is unset the secret becomes an empty string.
`BASE64.decode("")` succeeds and returns `[]`, but `HmacSha256::new_from_slice(&[])` panics
because HMAC requires a non-empty key.

Result: a missing or mis-encoded `POLY_API_SECRET` causes a hard process crash at the first
order placement rather than a clean startup error.

**Recommendation:** Convert to `Result`-returning errors:

```rust
let secret_bytes = BASE64.decode(&creds.secret)
    .map_err(|_| ExecutionError::Auth("invalid base64 API secret".into()))?;
let mut mac = HmacSha256::new_from_slice(&secret_bytes)
    .map_err(|_| ExecutionError::Auth("HMAC init failed: empty secret".into()))?;
```

And return `Result<L2Headers, ExecutionError>` from `build_l2_headers`.

---

### MEDIUM — Credentials loaded silently as empty strings

**File:** Referenced at credential-loading callsites (e.g. `data/examples/bot.rs:36-44`)

```rust
let private_key = std::env::var("POLY_PRIVATE_KEY").unwrap_or_default();
let api_key    = std::env::var("POLY_API_KEY").unwrap_or_default();
let api_secret = std::env::var("POLY_API_SECRET").unwrap_or_default();
```

Missing env vars silently become empty strings. The guard `exec_enabled = ... && !private_key.is_empty() && !api_key.is_empty()` skips execution if key fields are empty, but does not validate format. An incorrectly formatted `POLY_PRIVATE_KEY` (present but not a valid hex key) is only caught when the first signing attempt fails.

**Recommendation:** Fail fast at startup with explicit validation:

```rust
fn load_credentials() -> Result<(String, ApiCredentials), String> {
    let private_key = std::env::var("POLY_PRIVATE_KEY")
        .map_err(|_| "POLY_PRIVATE_KEY is not set")?;
    if private_key.trim_start_matches("0x").len() < 64 {
        return Err("POLY_PRIVATE_KEY is too short — expected 32-byte hex key".into());
    }
    let api_key = std::env::var("POLY_API_KEY")
        .map_err(|_| "POLY_API_KEY is not set")?;
    let api_secret = std::env::var("POLY_API_SECRET")
        .map_err(|_| "POLY_API_SECRET is not set")?;
    BASE64.decode(&api_secret)
        .map_err(|_| "POLY_API_SECRET is not valid base64")?;
    let api_passphrase = std::env::var("POLY_API_PASSPHRASE")
        .map_err(|_| "POLY_API_PASSPHRASE is not set")?;
    Ok((private_key, ApiCredentials { api_key, secret: api_secret, passphrase: api_passphrase }))
}
```

---

### LOW — Well-known test private key hardcoded in test module

**File:** `execution/polymarket/src/eip712.rs:128`

```rust
// Test private key (DO NOT use in production)
const TEST_PK: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
```

This is Hardhat account #0 — a widely published test key with zero real funds. It is
correctly guarded inside `#[cfg(test)]` and explicitly documented. This is standard practice.

**Risk:** Negligible. If someone loaded this key into production they would lose any real
funds sent to `0xf39F...2266`, but that's an operator error, not a code flaw.

**No action required.** Noted for completeness.

---

### LOW — Optimistic fill recording may over-count position on GTC partial fills

**File:** `execution/polymarket/src/client.rs:244-257`

```rust
// For GTC orders this is an optimistic estimate; a full fill feed via
// websocket would supersede this once implemented.
let fill = Trade { quantity: order.size, ... };
self.monitor.lock().await.record_fill(&fill);
```

GTC orders may partially fill. Recording the full requested size optimistically inflates
the position monitor, which could cause the risk limiter to fire prematurely (or
silently under-count exposure if a cancel follows). This is not a security vulnerability
but it affects the correctness of risk controls.

**Recommendation:** Once the WebSocket fill feed is wired up, remove or gate the optimistic
fill recording.

---

## Positive Findings

| Area | Assessment |
|------|-----------|
| Credential storage | All secrets loaded from env vars only; no hardcoded values in source |
| Config files | TOML configs contain no secrets; `PolymarketExecConfig` intentionally excludes all secret fields |
| `.env.example` | Documents required vars; all values are blank |
| `.gitignore` | Covers `*.pem`, `*.key`, `credentials/` |
| Transport security | All HTTP uses `https://clob.polymarket.com`; WebSocket uses `wss://` |
| HMAC signing | Correct HMAC-SHA256 with base64-encoded secret; timestamp in signed message provides replay resistance |
| EIP-712 signing | Uses `alloy` crate; correct domain separation; salt masked to IEEE 754 range |
| Error messages | Private key parse errors wrapped into `ExecutionError::Auth` — raw key not included in error text |
| Pre-trade risk checks | `LimitChecker::check()` called before every `place_order`; failed check blocks submission |
| Signing error | `sign_order` failure message is `"signing failed: {e}"` — `{e}` is a signing error, not the key itself |

---

## Summary

No critical vulnerabilities found. The highest-priority action is the custom `Debug` impl to
prevent latent credential logging (**HIGH**), followed by converting the `auth.rs` panics to
proper `Result` returns (**MEDIUM**). Both are straightforward code changes with no
architectural impact.

| Severity | Count | All Addressed? |
|----------|-------|----------------|
| Critical | 0 | — |
| High | 1 | No — follow-up issue created |
| Medium | 2 | No — follow-up issue created |
| Low | 2 | Accepted / tracked |
