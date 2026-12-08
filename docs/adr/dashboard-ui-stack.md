# Dashboard UI stack

Approved by the owner on 2026-12-08 in [issue #444](https://github.com/d-roak/glitch/issues/444).

The dashboard uses Vite, React, TypeScript, Tailwind CSS v4 and generated
shadcn/ui components. The neutral dark theme, icons and bundled typeface are
part of the local build. TanStack Table renders data tables. shadcn Charts and
Recharts render time series. [UI dependencies and licences](../ui.md).

This supersedes D11's no-JavaScript-dependency decision for the dashboard
only. Rust serves the production build and the existing studies pages. The
app uses one same-origin JSON client. Research accounting, order execution
and signing remain outside the dashboard. Without a feed API the app
displays labelled, synthetic data and simulates actions locally.

The build uses exact version pins, a committed pnpm lockfile, frozen install with disabled package
scripts and a CI audit of runtime dependencies. The release artifact lives in
`web/dist`. The operator opts into the SPA with `glitch-lab serve REGISTRY --web-dir web/dist`.
