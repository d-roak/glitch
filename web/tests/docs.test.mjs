import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { cp, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { fileURLToPath } from "node:url"

test("guide build emits static pages and rejects invalid contributions", async t => {
  const root = await mkdtemp(join(tmpdir(), "glitch-guide-"))
  t.after(() => rm(root, { recursive: true, force: true }))
  const fixture = path => join(root, path)
  await Promise.all([
    cp(new URL("../docs/", import.meta.url), fixture("web/docs"), { recursive: true }),
    mkdir(fixture(".github")),
    mkdir(fixture("docs/guide"), { recursive: true }),
  ])
  await writeFile(fixture("docs/record.md"), "# Historical record\n")
  await symlink(fileURLToPath(new URL("../node_modules", import.meta.url)), fixture("web/node_modules"))
  await cp(new URL("../../.github/docs-content.json", import.meta.url), fixture(".github/docs-content.json"))
  const front = "---\ntitle: Guide\ndescription: A checked guide.\norder: 0\n---\n\n"
  const build = async source => {
    await writeFile(fixture("docs/guide/index.md"), source)
    return spawnSync(process.execPath, [fixture("web/docs/build.mjs")], { encoding: "utf8", timeout: 10_000 })
  }
  const clean = await build(front + "## Detail\n\n[Jump](#detail)\n\n[Archive](../record.md#historical-record)\n\n```js # check\nassert.ok(mock)\n```\n")
  assert.equal(clean.status, 0, clean.stderr)
  const html = await readFile(fixture("web/dist/docs/index.html"), "utf8")
  assert.match(html, /href="\/docs\/index\.html#detail"/)
  assert.match(html, /blob\/main\/docs\/record\.md#historical-record/)
  assert.match(html, /<script src="\/docs\/search\.js" defer>/)
  assert.match(await readFile(fixture("web/dist/docs/llms.txt"), "utf8"), /\[Guide\]\(\/docs\/index\.html\): A checked guide\./)
  assert.match(await readFile(fixture("web/dist/docs/llms-full.txt"), "utf8"), /## Detail/)

  for (const [source, error] of [
    ["# Missing metadata", /missing front matter/],
    [front + "[Broken](missing.md)", /unresolved link/],
    [front + "[Broken](#missing)", /unresolved link/],
    [front + "[External](https://example.net)", /links must be relative/],
    [front + "Use http://service.internal for setup.", /disallowed local hostname/],
    [front + "```js # check\nassert.fail('expected failure')\n```\n", /mock example.*failed/],
  ]) {
    const result = await build(source)
    assert.equal(result.status, 1, String(error))
    assert.match(result.stderr, error)
  }
})
