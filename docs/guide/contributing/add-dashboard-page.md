---
title: Add a dashboard page
description: Wire a dashboard route, its data states, and navigation tests.
order: 9
---

# Add a dashboard page

- [ ] Add route parsing and canonical URLs in
  [dashboard routes](../../../web/src/lib/dashboard-routes.ts), render the
  page in [the page router](../../../web/src/page.tsx), and add a dock entry in
  [the workspace](../../../web/src/workspace.tsx) where relevant. Pages
  navigate only through their `navigate` prop: each window keeps its own
  location, so never read or push the browser URL from a page.
- [ ] Use the existing API boundary. Handle loading, empty, stale, and error
  states as applicable. Preserve mock labels and review the
  [viewer scope](../../../AGENTS.md#scope-boundaries).
- [ ] Test direct links, navigation, and the API response shape in
  [dashboard tests](../../../web/tests/). Exercise the page in mock mode
  where the backend has fixtures.

From the repository root, after [setup](setup.md), run these checks.

```sh
pnpm --dir ../glitch-web run typecheck
pnpm --dir ../glitch-web run lint
pnpm --dir ../glitch-web test
pnpm --dir ../glitch-web run build
```
