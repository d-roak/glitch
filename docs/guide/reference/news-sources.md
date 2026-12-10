---
title: News source configuration
description: Look up the fields and validation rules for crypto news sources.
order: 3
---

# News source configuration

In non-mock mode, `GLITCH_NEWS_CONFIG` points to a TOML file such as
[`config/news-sources.toml`](../../../config/news-sources.toml). An unset
variable leaves external news disabled. Mock mode uses bundled feed fixtures
and skips the configured file. News covers crypto.

The file must be UTF-8 and at most 32 KiB. It requires a `sources` array with
at most 16 entries, each written as a `[[sources]]` table. All fields below are
required and have no defaults. Unknown fields are rejected, and disabled
entries must also pass validation.

| Field | Type | Validation |
| --- | --- | --- |
| `id` | String | Unique, 1–80 lowercase ASCII letters, digits or hyphens |
| `name` | String | Nonblank after trimming, at most 120 bytes |
| `url` | String | At most 2,048 bytes. HTTPS on port 443, with a public dotted domain (loopback and local-only names are refused) and without credentials or a fragment |
| `terms` | String | Parses as a URL with the HTTPS scheme |
| `enabled` | Boolean | Only `true` entries are polled. Use `false` for inactive sources |

The bundled configuration sets every entry to `enabled = false`. Enable only
sources whose publisher terms permit this use.

| Startup validation error | Cause |
| --- | --- |
| `news source configuration exceeds 32 KiB` | File exceeds 32,768 bytes |
| `invalid or duplicate news source configuration` | Too many entries, repeated ID or a field that fails validation |
