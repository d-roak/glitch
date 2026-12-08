# Dashboard stack

Accepted by the owner on 2026-12-08 in issue #444.

The research dashboard uses React and TypeScript with Vite, Tailwind CSS v4,
and generated neutral shadcn/ui components. The interface is dark only and
uses bundled fonts. Radix provides UI primitives, TanStack Table renders data
tables, and shadcn Chart with Recharts renders evidence series. The repository
pins the dependency versions and installs from the frozen pnpm lockfile with
lifecycle scripts disabled.

This decision supersedes D11's no-JavaScript-dependency provision for the
dashboard only. The Rust viewer serves the compiled static bundle. Browser data
requests use the same origin. Research archive pages remain server rendered
under /studies/ and the execution boundary is unchanged.
