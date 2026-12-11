---
title: News source configuration
description: Look up the fields and validation rules for crypto news sources.
order: 3
---

# News source configuration

News covers crypto. In non-mock mode, live news always runs and reads two
source lists: configured sources from a TOML file, and custom feeds added from
the dashboard. Mock mode uses bundled feed fixtures, skips both lists and
refuses custom feed changes with 409.

## Configured sources

`GLITCH_NEWS_CONFIG` points to a TOML file such as
[`config/news-sources.toml`](../../../config/news-sources.toml). An unset
variable means no configured sources. Custom feeds still work.

The file must be UTF-8 and at most 32 KiB. It requires a `sources` array with
at most 16 entries, each written as a `[[sources]]` table. All fields below are
required and have no defaults. Unknown fields are rejected, and disabled
entries must also pass validation.

| Field | Type | Validation |
| --- | --- | --- |
| `id` | String | Unique, 1–80 lowercase ASCII letters, digits or hyphens |
| `name` | String | Nonblank after trimming, at most 120 bytes |
| `url` | String | Unique, at most 2,048 bytes. HTTPS on port 443, with a public dotted domain (loopback and local-only names are refused) and without credentials or a fragment |
| `terms` | String | Parses as a URL with the HTTPS scheme |
| `enabled` | Boolean | Only `true` entries are polled. Use `false` for inactive sources |

The bundled configuration sets every entry to `enabled = false`. Enable only
sources whose publisher terms permit this use.

| Startup validation error | Cause |
| --- | --- |
| `news source configuration exceeds 32 KiB` | File exceeds 32,768 bytes |
| `invalid or duplicate news source configuration` | Too many entries, an ID or URL repeated across configured and custom sources, or a field that fails validation |

## Custom feeds

Custom feeds are stored in `news-custom.json` in the archive root. The same
file lists configured sources hidden from the dashboard under `removed`:

```json
{"sources": [{"id": "custom-my-feed", "name": "My Feed", "url": "https://news.example.com/feed.xml"}],
 "removed": ["coindesk"]}
```

The server writes this file through a temporary file and a rename. At startup
it applies the same checks as the API below. A file over 64 KiB, an unknown
field, more than 16 entries, an `id` without the `custom-` prefix, a repeated
`id` or `url`, or an entry that fails validation stops startup. So does a
`removed` ID listed twice or one that is not a configured source; the error
names the ID. A missing file means no custom feeds, and a missing `removed`
means no hidden sources.

Custom feeds are polled like enabled configured sources. They have no `terms`
on record, so only add feeds whose publisher terms permit this use.

### `GET /api/news/sources`

Each source in `sources` (and in the `sources` list of `GET /api/news`) has
this shape:

```json
{"id": "custom-my-feed", "name": "My Feed", "status": "pending", "last_fetch": null,
 "error": null, "terms": null, "custom": true}
```

`custom` is `false` and `terms` is the configured URL for TOML sources.

### `POST /api/news/sources`

Requires `Content-Type: application/json` and no query string. The body is
`{"name": "...", "url": "..."}`. Other fields are rejected.

| Field | Validation |
| --- | --- |
| `name` | Nonblank after trimming, at most 120 bytes. Stored trimmed |
| `url` | At most 2,048 bytes. Same rules as a configured `url` |

The server picks the ID: `custom-` plus the name in lowercase ASCII letters and
digits joined by single hyphens, at most 80 bytes. A name with no ASCII letters
or digits becomes `custom-feed`. If the ID is taken, `-2`, `-3` and so on are
appended. The poller fetches a new feed right away instead of waiting for the
next 15-minute round.

If the URL belongs to a configured source that was removed, the request
restores that source instead. The response carries its own ID, name and
`terms` with `custom: false`, and the posted name is ignored. An enabled
source is fetched right away. A source with `enabled = false` comes back with
status `disabled` and is not polled. Restoring does not count toward the limit
of 16 custom feeds.

| Status | Cause |
| --- | --- |
| 201 | Added or restored. Body is `{"source": {...}}` |
| 400 | Query string, malformed JSON, unknown field, or a field that fails validation |
| 409 | The URL is already a configured or custom source, 16 custom feeds exist, or mock mode |
| 415 | Missing or different `Content-Type` |

### `DELETE /api/news/sources/<id>`

Takes no body and no query string. Works on any source. A custom feed is
deleted along with its cached articles and its entry in `news-custom.json`. A
configured source stays in the TOML file but is hidden: it leaves the sources
list and the poller, its cached articles are dropped, and its ID is added to
`removed`. Post its URL to bring it back.

| Status | Cause |
| --- | --- |
| 200 | Deleted. Body is `{"deleted": true}` |
| 400 | Query string or a body |
| 404 | No visible source has this ID |
| 409 | Mock mode |

Other methods on `/api/news` routes return 405.
