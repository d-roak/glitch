---
title: Company configuration
description: Look up the fields and validation rules for the bundled crypto company registry.
order: 2
---

# Company configuration

[`config/companies.toml`](../../../config/companies.toml) is embedded when
Feeds builds. In non-mock mode, `GLITCH_COMPANIES_ENABLED=1` loads it.
Unset or `0` disables the registry. Any other value is rejected. Mock mode
uses a separate bundled fixture.

The file contains a required array of `[[companies]]` tables. Unknown fields
are rejected at every level.

| Field | Type and default | Validation |
| --- | --- | --- |
| `id` | Required string | Unique ID of 1–80 lowercase ASCII letters, digits or hyphens |
| `class` | Required string | `crypto` |
| `name`, `jurisdiction`, `notes` | Required text facts | Nonempty, trimmed, without control characters |
| `type` | Required type fact | One of the types below |
| `website` | Required text fact | HTTPS URL with a host and without credentials, or `unknown` |
| `tokens`, `aliases` | Required arrays of text facts | Plain text values. Aliases share the ID uniqueness check, after lowercasing |
| `equity_identifier` | Optional text fact | Absent by default. Plain text when present |
| `related_markets` | Required array of market facts | Each value has only `pair` and `venue`, both strings that together identify a known crypto venue page |

A fact contains three required fields.

| Field | Validation |
| --- | --- |
| `value` | Text, company type or market table, according to the containing field |
| `source` | HTTPS URL with a host and without credentials |
| `checked` | String containing a valid `YYYY-MM-DD` date |

Company types are `exchange`, `stablecoin_issuer`, `custodian`, `miner`,
`protocol_or_foundation`, `market_maker`, `fund_or_treasury_company`,
`infrastructure` and `other`.

| Startup validation error | Cause |
| --- | --- |
| `invalid or duplicate company ID` | Malformed ID or existing ID or alias |
| `duplicate company alias` | Lowercased alias collides with an ID or alias already read |
| `facts require an HTTPS source and a valid YYYY-MM-DD check date` | Invalid source URL or calendar date |
| `facts require a nonempty plain-text value` | Empty text, surrounding whitespace or control characters |
| `website must be HTTPS or unknown` | Website value fails both accepted forms |
| `unknown crypto venue page` | The pair and venue do not identify a supported crypto venue page |
