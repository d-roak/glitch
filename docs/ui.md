# Web UI (shadcn/ui)

The dashboard is a single-page app in `web/`: Vite, React, TypeScript, Tailwind CSS v4 and
[shadcn/ui](https://ui.shadcn.com) (MIT) with the `radix-nova` style and the `neutral` base colour.
Owner decisions (2026-12-08): real shadcn/ui, dark theme only, black and white with colour only in
graphs and status accents. The `dark` class is set on `<html>`; there is no light theme and no toggle.
The sidebar's primary colour is white, not shadcn's default blue.

## Rules
- The app talks only to the same-origin JSON API and makes no external request at runtime; fonts are bundled.
- The package manager is **pnpm** (pinned in `package.json` as `packageManager`). Exact dependency versions, a committed
  `pnpm-lock.yaml`, and `pnpm install --frozen-lockfile --ignore-scripts` everywhere (`web/.npmrc` sets
  `ignore-scripts=true`); pnpm also blocks dependency build scripts until approved, and none are approved.
  pnpm's `minimumReleaseAge` default stays on, so a freshly published package version cannot be added right away;
  do not add `minimumReleaseAgeExclude` entries without an owner decision.
- Add components with `pnpm dlx shadcn@latest add <name>` from `web/`; review the generated files like any other code.
- The `cn` helper is the canonical `clsx` + `tailwind-merge` pair (not the `cn` package).
- Build on the viewer host:

  ```sh
  cd web
  pnpm install --frozen-lockfile --ignore-scripts
  NODE_OPTIONS=--max-old-space-size=1536 pnpm run build
  ```

  The build writes to the ignored `web/dist` directory. CI uses Node 24 and the pnpm version pinned in
  `package.json`, then runs type checking, lint, Node's built-in unit test runner, the same capped build
  and `pnpm audit --prod --audit-level high`.

## Direct dependencies
| Package | Licence | Why |
| --- | --- | --- |
| react, react-dom | MIT | UI runtime |
| tailwindcss, @tailwindcss/vite, tw-animate-css | MIT | styling and shadcn animations |
| radix-ui | MIT | accessible primitives used by shadcn components |
| class-variance-authority, clsx, tailwind-merge | Apache-2.0, MIT | variant and class-name helpers |
| lucide-react | ISC | icons |
| recharts | MIT | shadcn Chart (graphs and diagrams) |
| @tanstack/react-table | MIT | data tables |
| react-day-picker, date-fns | MIT | calendar and period picker |
| sonner | MIT | toasts |
| shadcn | MIT | Tailwind layer (`shadcn/tailwind.css`) and the CLI |
| @fontsource-variable/geist | OFL-1.1 | bundled font |
| vite, @vitejs/plugin-react, typescript, oxlint, @types/* | MIT, Apache-2.0 | build, type check, lint |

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

The UI adapter in `web/src/markets/api.ts` defines the response shape used by
the browser tests while the feeds API is developed in #606 and the AMM/pAMM
adapters in #607. Verify the actual response shapes and units before claiming
end-to-end integration. The dashboard has no fixture fallback.

- `GET /api/markets` returns `{mock,pairs}`. A pair has `id,label,base,quote,venues`.
  Each venue has `id,name,kind`. Route IDs use letters, digits, dot, underscore
  and hyphen, start with a letter or digit and are at most 128 characters.
- Other endpoints return `{mock,status,source_time_ms,data}`. Source times use
  UTC epoch milliseconds. Status is `ok`, `stale`, `missing`, or
  `not_supported`. Missing or unsupported responses carry null data. For
  order-book levels, the enclosing snapshot supplies the common source time.
- Venue `/stats` returns individual timestamped values or null. Funding is a
  fraction, next funding an epoch timestamp, mark and oracle in quote currency
  per base unit, and 24-hour volume and open interest in quote currency.
  `/candles?interval=` returns timestamped OHLC and nullable base volume.
  `/trades` returns timestamped prices, base sizes and buy/sell sides.
  Venue `/book` returns bids and asks for a CLOB, and size/bid/ask quotes with
  their source times for AMMs and pAMMs.
- Pair `/quotes?size=&window=` takes quote-currency size and a window in seconds.
  Each venue returns a fee label and timestamped samples with raw and
  reference-relative bps prices. Unavailable samples break chart lines.
  Ranking uses the latest sample only. Pair `/depth` returns cumulative
  base size by bps offset, with a timed reference mid and per-venue status.
