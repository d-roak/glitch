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
serves JSON and redirects only. The standalone SPA shows labelled synthetic
examples when the Lab API is absent and an unavailable state for missing reports.

To exercise Compare, Series quality and Maker competition with deterministic
inputs, seed a new or empty directory and serve it with the built dashboard:

```sh
glitch-lab seed-mock /tmp/glitch-lab-mock
glitch-lab serve /tmp/glitch-lab-mock --web-dir web/dist
```

Open `/compare`, `/series-quality` or `/maker-competition` on the listener
address. The seeded directory has its own registry and mock marker. Lab parses
the input files through its regular report readers and labels the responses
and dashboard as mock. Use a fresh directory to seed again.
