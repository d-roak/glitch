# Web UI (shadcn/ui)

The dashboard is a single-page app in the [glitch-web](https://github.com/glitch-trading/glitch-web) repository: Vite, React, TypeScript, Tailwind CSS v4 and
[shadcn/ui](https://ui.shadcn.com) (MIT) with the `radix-nova` style and the `neutral` base colour.
Owner decisions (2026-12-08): real shadcn/ui, dark theme only, black and white with colour only in
graphs and status accents. The `dark` class is set on `<html>`; there is no light theme and no toggle.
The sidebar's primary colour is white, not shadcn's default blue.

## Rules
- The app talks only to the same-origin JSON API and makes no external request at runtime; fonts are bundled.
- The package manager is **pnpm** (pinned in `package.json` as `packageManager`). Exact dependency versions, a committed
  `pnpm-lock.yaml`, and `pnpm install --frozen-lockfile --ignore-scripts` everywhere (`.npmrc` sets
  `ignore-scripts=true`); pnpm also blocks dependency build scripts until approved, and none are approved.
  pnpm's `minimumReleaseAge` default stays on, so a freshly published package version cannot be added right away;
  do not add `minimumReleaseAgeExclude` entries without an owner decision.
- Add components with `pnpm dlx shadcn@latest add <name>` from glitch-web; review the generated files like any other code.
- The `cn` helper is the canonical `clsx` + `tailwind-merge` pair (not the `cn` package).
- Build on the viewer host:

  ```sh
  cd web
  pnpm install --frozen-lockfile --ignore-scripts
  NODE_OPTIONS=--max-old-space-size=1536 pnpm run build
  ```

  The build writes to the ignored `dist` directory. CI uses Node 24 and the pnpm version pinned in
  `package.json`, then runs type checking, lint, Node's built-in unit test runner, the same capped build
  and `pnpm audit --prod --audit-level high`.

## Direct dependencies
| Package | Licence | Why |
| --- | --- | --- |
| react, react-dom | MIT | UI runtime |
| tailwindcss, @tailwindcss/vite, tw-animate-css | MIT | styling and shadcn animations |
| radix-ui | MIT | accessible primitives used by shadcn components |
| class-variance-authority | Apache-2.0 | component variants |
| clsx, tailwind-merge | MIT | class-name helpers |
| lucide-react | ISC | icons |
| recharts | MIT | shadcn Chart (graphs and diagrams) |
| @tanstack/react-table | MIT | data tables |
| react-day-picker, date-fns | MIT | calendar and period picker |
| sonner | MIT | toasts |
| shadcn | MIT | Tailwind layer (`shadcn/tailwind.css`) and the CLI |
| @fontsource-variable/geist | OFL-1.1 | bundled font |
| lightweight-charts | Apache-2.0 | market candle charts |
| @codemirror/autocomplete, @codemirror/commands, @codemirror/lang-python, @codemirror/language, @codemirror/lint, @codemirror/search, @codemirror/state, @codemirror/theme-one-dark, @codemirror/view | MIT | strategy editor, Python syntax, diagnostics, commands and search |
| vite, @vitejs/plugin-react | MIT | bundle and compile the app |
| typescript | Apache-2.0 | type checking |
| @types/node, @types/react, @types/react-dom | MIT | build and UI type declarations |
| oxlint | MIT | linting |
| markdown-it | MIT | render dashboard documentation |
| yaml | ISC | read documentation metadata |

Feed detail plots up to 24 hours of fetch-ledger evidence, independently of the
selected coverage period. An ingest dot uses the recorded retrieval time minus
the close of the newest bucket in that window. Repeated and older windows do
not add dots. With earlier ledger evidence, the chart can show age at the start
of the range, and it shows age at response time without inventing latency
samples. Archive-only feeds with no fetch ledger have no chart history.

## Markets

Data → Markets reads the same-origin market catalog. A pair opens the venue
comparison, and a venue opens its candle and liquidity view. The CLOB panel
groups displayed price levels away from the raw top of book. Its mid and size
imbalance use the ungrouped snapshot. Pool views consume quoted sizes and
sampled depth. The frontend does not infer a pool curve.

TradingView Lightweight Charts™ is bundled locally and loaded on demand
(Apache-2.0). Copyright © 2025 [TradingView, Inc.](https://www.tradingview.com/).
The candle panel displays the attribution. See the [upstream NOTICE](https://github.com/tradingview/lightweight-charts/blob/v5.0.9/NOTICE).

### Market API integration

The browser decodes the decimal strings and source timestamps documented by
the feeds API in #606. Quotes use a base-asset size and the API's named windows.
The table displays the server's latest ranking and fee assumptions. The depth
chart labels the API's reference mid and uses a logarithmic base-size axis.
Unavailable quote sides break their own chart lines, and the stats panel shows
the units reported by each venue.

Compose mock mode exposes ETH/USDC pAMM ladders from the block-pinned
EVM sampler. The ladder retains the block, source time, fee assumption,
quoter gas units, missing sides, and failed exact-input samples. The browser
smoke visits both pAMM venues through the authenticated feeds API. Pool depth,
time-series quotes, candles, trades, and stats are unavailable from this
sampler. AMM adapters and real market discovery remain outside this slice.
