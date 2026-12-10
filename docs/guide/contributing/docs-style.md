---
title: Documentation style
description: Add a verified guide page and check its links, metadata, and mock examples.
order: 101
---

## Add a page

1. Put one topic in a short Markdown file in the corresponding guide directory. Each directory has an `index.md`.
2. Begin with YAML front matter containing `title`, `description` and `order`. Use one or two plain sentences for the description and a nonnegative integer for the order. The page title is already rendered as the level-one heading.
3. Link to the new page from its section index. Use relative Markdown paths such as [the glossary](../glossary.md). Use heading fragments for specific sections.
4. Verify each statement against the code on main and run every example. Document shipped behavior and record any in-flight dependencies in the pull request.
5. Define each shared term once in the glossary and reuse it consistently. Explain decisions in plain language and use small worked examples, lists or tables.

Link to existing records with a relative path, such as the [documentation archive index](../../README.md). Relative links to archive records and repository source open the original files in the repository. Keep research records in their existing locations. Keep the guide crypto-first. Cover real-world assets on crypto venues as market data. Guide examples are for research and paper workflows. State their limits and omit advice, profit claims, or performance claims.

Use placeholders, `example.net`, or documentation IP ranges. Omit private infrastructure details, credentials, and comparisons to other products. CI checks the guide against a separate content policy.

## Check a mock example

Label mock data and describe exactly what the result demonstrates. To execute a JavaScript fence at build time, put `# check` after the fence language. The harness provides `assert` and the `mock` flag. Keep examples self-contained and use synthetic inputs.

```js # check
const samples = [2, 4, 6]
assert.equal(mock, true)
assert.equal(samples.reduce((sum, item) => sum + item, 0) / samples.length, 4)
```

This checks the mean for three mock observations. It gives no evidence about live markets.

Run `pnpm --dir ../glitch-web docs:build` from this repository after installing the locked glitch-web dependencies. It reads the guide from `../glitch-core` or `GLITCH_CORE_DIR`. CI runs the same build with networking disabled. Publish the resulting static files with the dashboard bundle.
