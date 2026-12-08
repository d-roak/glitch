# React + TypeScript + Vite

This template provides a minimal setup to get React working in Vite with HMR and some Oxlint rules.

Currently, two official plugins are available:

- [@vitejs/plugin-react](https://github.com/vitejs/vite-plugin-react/blob/main/packages/plugin-react) uses [Oxc](https://oxc.rs)
- [@vitejs/plugin-react-swc](https://github.com/vitejs/vite-plugin-react/blob/main/packages/plugin-react-swc) uses [SWC](https://swc.rs/)

## React Compiler

The React Compiler is not enabled on this template because of its impact on dev & build performances. To add it, see [this documentation](https://react.dev/learn/react-compiler/installation).

## Expanding the Oxlint configuration

If you are developing a production application, we recommend enabling type-aware lint rules by installing `tsrs` and editing `.oxlintrc.json`:

```json
{
  "$schema": "./node_modules/oxlint/configuration_schema.json",
  "plugins": ["react", "typescript", "oxc"],
  "options": {
    "typeAware": true
  },
  "rules": {
    "react/rules-of-hooks": "error",
    "react/only-export-components": ["warn", { "allowConstantExport": true }]
  }
}
```

See the [Oxlint rules documentation](https://oxc.rs/docs/guide/usage/linter/rules) for the full list of rules and categories.

### Lab reports

Start `glitch-lab serve` with `--web-dir web/dist` to open Studies, Runs,
Ledger, Compare, Series quality, Maker competition, the hypothesis funnel,
and run detail in the dashboard. The matching read-only `/api/lab/` endpoints
serve the registry snapshot and optional reports. Run details live at
`/run/:id` to fit the deployed router. Starting Lab without a web bundle
serves JSON and redirects only. The dashboard shows a request error when the Lab API is absent and an
unavailable state for missing reports.

To exercise all Lab pages with deterministic inputs, seed a new or empty
directory and serve it with the built dashboard:

```sh
glitch-lab seed-mock /tmp/glitch-lab-mock
glitch-lab serve /tmp/glitch-lab-mock --web-dir web/dist
```

Open `/studies`, `/run/1`, `/funnel`, or `/ledger` on the listener address. The seeded directory has its own registry and mock marker. Lab parses
the input files through its regular report readers and labels the responses
and dashboard as mock. Use a fresh directory to seed again.

### Container operations

The Containers sidebar links to `/system/containers`, `/system/logs`, and
`/system/terminal`. The admin gateway must authenticate every request to
`/system`, `/system/*`, and `/api/system/*`. After authenticating page requests,
serve the dashboard index with the requested URL intact and without caching.
The standalone Rust dashboard servers do not expose these page routes. Route
the API requests to the separately authenticated container service from #520.
The gateway owns the service authentication header. The browser only makes
same-origin GETs, with no redirects or response caching.

The container service provides these wire shapes:

- `GET /api/system/containers` returns the inventory array, directly or under
  `containers`. Use canonical Docker names without the leading slash for the log
  picker. Fields include `name`, `image`, `state`, `health`, `since`, `created`,
  `restarts`, `cpu`, `memory`, and `ports`. Use null for unavailable measurements.
- `GET /api/system/logs` uses `source=container:<name>`, `since` as a relative
  duration (`15m`, `1h`, `24h`, `7d`), search text in `q`, and `limit=500`.
  It returns chronological string `lines`, a `cursor`, `truncated`, and `status`.
  The cursor identifies the last consumed checkpoint. The dashboard displays
  when the selected window reached a limit.
- Follow uses the same filters, `follow=1`, and the last cursor. Return one
  bounded UTF-8 `text/event-stream` window with the JSON page in the `end`
  event. The status tells the browser whether the window completed, more data
  remains, or the cursor could not advance. The browser reconnects on normal
  completion and stops on a non-advancing limit or an unexpected disconnect.
  Disable proxy buffering and caching for this route.
- `GET /api/system/terminal` returns `{configured,url}`. The terminal service
  must enforce its own access policy. The dashboard links to an operator-provided
  HTTPS URL on a separate hostname. It neither embeds nor proxies the terminal.

There is no container demo response. The development server can render the page
shell, but inventories, logs, and the terminal link require the admin API.
