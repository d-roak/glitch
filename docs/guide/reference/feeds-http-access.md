---
title: Feeds HTTP access
description: Check the Host and Origin rules for Feeds requests and identify mock responses.
order: 4
---

# Feeds HTTP access

| Request field | Rule |
| --- | --- |
| `Host` | Required. Direct requests must match the numeric bind authority. A proxy host must match a DNS name supplied with `--allowed-host` (case-insensitive). |
| `Origin` | Required except for GET and HEAD. When present, it must exactly match the expected scheme and lowercased Host. The scheme is `http` for direct requests and `https` for allowed proxy hosts. |
| `X-Glitch-Proxy-Token` | Required on every request when the wildcard listener is configured. The request value must match the token loaded from the file supplied with `--proxy-token-file`. |

A valid host and origin are access checks. Each route still enforces its own
methods and parameters.

Pass `--mock` to the Feeds `serve` command to select synthetic sources. Route JSON objects
receive `"mock": true`. Access checks happen before the route receives a
request. Mock responses can help check data shape and paper workflows.

## Health

`GET /api/health` takes no parameters and returns HTTP 200 with a `feeds`
array. It lists only lagging or stalled feeds that are being followed.
Each row has `id`, `follow_state` and `data_age_seconds`.

The health test uses a latest timestamp of 60,000 ms and a current timestamp
of 300,000 ms. It reports the difference as 240 seconds.

| HTTP status and JSON error | Cause |
| --- | --- |
| 403 `request not authorized` | Host, Origin or proxy token fails the access check |
| 500 `internal error` | The handler could not compute health. Feeds logs the underlying error. |
