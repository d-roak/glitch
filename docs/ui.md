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
- Build: `cd web && pnpm install --frozen-lockfile --ignore-scripts && pnpm run build` (keep Node under 1.5 GB:
  `NODE_OPTIONS=--max-old-space-size=1536`). Output is `web/dist` (git-ignored).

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

## Serving

Build with `pnpm run build` and pass `--web-dir web/dist` to `glitch-lab serve`
to serve the dashboard. The legacy viewer is available under `/studies/`.
Mount the feed service under `/api/` at the same origin when connecting a
registry. Without that mount, the dashboard enters demo mode. The feed
service currently accepts calendar months and has no cancel endpoint.
