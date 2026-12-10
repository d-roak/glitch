import { createHash } from "node:crypto"
import { execFile } from "node:child_process"
import { isIP } from "node:net"
import { mkdir, readFile, readdir, realpath, rm, stat, writeFile } from "node:fs/promises"
import { dirname, join, normalize } from "node:path/posix"
import { fileURLToPath } from "node:url"
import { promisify } from "node:util"
import MarkdownIt from "markdown-it"
import { parse } from "yaml"

const guide = fileURLToPath(new URL("../../docs/guide/", import.meta.url))
const repository = fileURLToPath(new URL("../../", import.meta.url))
const output = new URL("../dist/docs/", import.meta.url)
const policy = JSON.parse(await readFile(new URL("../../.github/docs-content.json", import.meta.url), "utf8"))
const patterns = Object.entries(policy.patterns).map(([label, pattern]) => [label, new RegExp(pattern, "im")])
const bannedNames = new Set(policy.nameHashes)
const md = new MarkdownIt({ html: false })
md.validateLink = () => true // Validate and rewrite every link before rendering.
const escape = md.utils.escapeHtml
const pages = new Map()
const run = promisify(execFile)

function requireRule(condition, path, message) {
  if (!condition) throw new Error(`${path}: ${message}`)
}

function checkContent(path, content) {
  for (const [label, pattern] of patterns) {
    requireRule(!pattern.test(content), path, `disallowed ${label}`)
  }
  for (const candidate of content.match(/\b\d+(?:\.\d+){3}\b|\[[a-f\d:.]+\]|(?<![\w:])[a-f\d]*:[a-f\d.:]*:[a-f\d.:]+/gi) ?? []) {
    const address = candidate.replace(/^\[|\]$/g, "")
    requireRule(!isIP(address) || /^(?:192\.0\.2\.|198\.51\.100\.|203\.0\.113\.|2001:db8:)/i.test(address),
      path, "use a documentation IP address")
  }
  const words = content.toLowerCase().match(/[a-z0-9]+/g) ?? []
  for (let index = 0; index < words.length; index++) {
    for (let length = 1; length <= 3 && index + length <= words.length; length++) {
      const digest = createHash("sha256").update(words.slice(index, index + length).join("")).digest("hex")
      requireRule(!bannedNames.has(digest), path, "disallowed product name")
    }
  }
}

async function collect(directory = "") {
  const entries = await readdir(join(guide, directory), { withFileTypes: true })
  requireRule(entries.some(entry => entry.isFile() && entry.name === "index.md"), directory || "guide", "missing index.md")
  for (const entry of entries) {
    const path = join(directory, entry.name)
    // This helper updates checked-in Markdown and runs outside the site build.
    if (path === "strategies/generate_api.py" && entry.isFile()) continue
    requireRule(/^[a-z0-9/-]+(?:\.md)?$/.test(path), path, "use lowercase Markdown paths")
    if (entry.isDirectory()) {
      await collect(path)
      continue
    }
    requireRule(entry.isFile() && path.endsWith(".md"), path, "expected a regular Markdown page")
    const source = (await readFile(join(guide, path), "utf8")).replaceAll("\r\n", "\n")
    checkContent(path, source)
    const front = /^---\n([\s\S]+?)\n---\n([\s\S]*)$/.exec(source)
    requireRule(front, path, "missing front matter")
    const meta = parse(front[1])
    requireRule(meta && Object.keys(meta).sort().join(",") === "description,order,title", path, "expected title, description and order")
    for (const key of ["title", "description"]) {
      requireRule(typeof meta[key] === "string" && meta[key].trim() && !/[\r\n]/.test(meta[key]), path, `invalid ${key}`)
    }
    requireRule(Number.isSafeInteger(meta.order) && meta.order >= 0, path, "order must be a nonnegative integer")
    const body = front[2].trim()
    const tokens = md.parse(body, {})
    const anchors = headingAnchors(tokens)
    pages.set(path, { ...meta, path, body, tokens, anchors, url: `/docs/${path.replace(/\.md$/, ".html")}` })
  }
}

function headingAnchors(tokens) {
  const anchors = new Set()
  tokens.forEach((token, index) => {
    if (token.type !== "heading_open") return
    const heading = tokens[index + 1].children.map(child => child.content).join("")
    const slug = heading.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s+/g, "-") || "section"
    let anchor = slug
    for (let suffix = 1; anchors.has(anchor); suffix++) anchor = `${slug}-${suffix}`
    anchors.add(anchor)
    token.attrSet("id", anchor)
  })
  return anchors
}

async function repositoryTarget(path, fragment) {
  if (!path.startsWith("../")) return
  const candidate = join(guide, path).replace(/\/$/, "")
  if (!candidate.startsWith(repository) || `${candidate}/`.startsWith(guide)) return
  const relative = candidate.slice(repository.length)
  const rootFiles = ["AGENTS.md", "Cargo.toml", "compose.yaml", "justfile", "rust-toolchain.toml"]
  const sourceDirectories = ["docs", "crates", "config", "deploy", "python", "web"]
  const [directory, ...parts] = relative.split("/")
  const sourcePath = (sourceDirectories.includes(directory) ||
    (directory === ".github" && parts[0] === "workflows")) &&
    parts.length > 0 && parts.every(part => /^[\w-][\w.-]*$/.test(part))
  if (!rootFiles.includes(relative) && !sourcePath) return
  try {
    if (await realpath(candidate) !== candidate) return
    const metadata = await stat(candidate)
    if (!metadata.isDirectory() && !metadata.isFile()) return
    if (fragment && (!metadata.isFile() || !relative.endsWith(".md"))) return
    const anchors = fragment ? headingAnchors(md.parse(await readFile(candidate, "utf8"), {})) : new Set()
    const file = relative.split("/").map(encodeURIComponent).join("/")
    const view = metadata.isDirectory() ? "tree" : "blob"
    return { url: `https://github.com/glitch-trading/glitch/${view}/main/${file}`, anchors }
  } catch (error) {
    if (error.code !== "ENOENT" && error.code !== "ENOTDIR") throw error
  }
}

async function validateLinks(page, tokens) {
  for (const token of tokens) {
    if (token.type === "image") throw new Error(`${page.path}: use text or tables in the guide`)
    if (token.type === "link_open") {
      const href = decodeURIComponent(token.attrGet("href"))
      requireRule(!/^(?:\/|[\w+.-]+:)|[\\?]/.test(href) && [...href].every(char => char.charCodeAt(0) >= 32),
        page.path, "links must be relative")
      const [file, fragment, extra] = href.split("#")
      const path = normalize(join(dirname(page.path), file))
      const target = file ? pages.get(path) ?? await repositoryTarget(path, fragment) : page
      requireRule(target && extra === undefined && (!fragment || target.anchors.has(fragment)),
        page.path, `unresolved link ${href}`)
      token.attrSet("href", target.url + (fragment ? `#${encodeURIComponent(fragment)}` : ""))
    }
    if (token.children) await validateLinks(page, token.children)
  }
}

async function checkExamples(page) {
  for (const token of page.tokens) {
    if (token.type !== "fence") continue
    const lines = token.content.trimStart().split("\n")
    const marked = lines[0].trim() === "# check" || /(?:^|\s)# check$/.test(token.info.trim())
    if (!marked) continue
    requireRule(/^(?:js|javascript)(?:\s+# check)?$/.test(token.info.trim()),
      page.path, "checked examples must be JavaScript")
    if (lines[0].trim() === "# check") lines.shift()
    const script = `import assert from "node:assert/strict";\nconst mock = true;\n${lines.join("\n")}`
    try {
      await run(process.execPath, ["--permission", "--input-type=module", "--eval", script],
        { env: { GLITCH_MOCK: "1" }, timeout: 5000 })
    } catch (error) {
      throw new Error(`${page.path}: mock example at body line ${token.map[0] + 1} failed\n${error.stderr || error.message}`)
    }
  }
}

function pageHtml(page, ordered) {
  const links = ordered.map(item => `<li><a href="${item.url}"${item === page ? ' aria-current="page"' : ""}>${escape(item.title)}</a></li>`).join("\n")
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(page.title)} · glitch guide</title>
<link rel="icon" type="image/svg+xml" href="/favicon.svg">
<meta name="description" content="${escape(page.description)}">
<link rel="stylesheet" href="/docs/guide.css"><script src="/docs/search.js" defer></script></head>
<body><a class="skip" href="#content">Skip to content</a>
<header><a class="brand glitch" href="/">glitch</a><span class="dot" aria-hidden="true">·</span><a href="/docs/">Guide</a><a class="right" href="/strategies">Dashboard</a></header>
<div class="layout"><aside>
<label for="search">Search the guide</label><input id="search" type="search" autocomplete="off">
<p id="status" role="status"></p><ul id="results"></ul>
<nav aria-label="Guide"><ul>${links}</ul></nav>
</aside><main id="content"><h1>${escape(page.title)}</h1><p class="description">${escape(page.description)}</p>
${md.renderer.render(page.tokens, md.options, {})}</main></div></body></html>
`
}

async function emit(name, content) {
  const target = new URL(name, output)
  await mkdir(new URL("./", target), { recursive: true })
  await writeFile(target, content)
}

await collect()
const ordered = [...pages.values()].sort((a, b) => a.order - b.order || (a.path < b.path ? -1 : 1))
for (const page of ordered) {
  await validateLinks(page, page.tokens)
  await checkExamples(page)
}
await rm(output, { force: true, recursive: true })
for (const page of ordered) await emit(page.url.slice("/docs/".length), pageHtml(page, ordered))
for (const file of ["guide.css", "search.js"]) await emit(file, await readFile(new URL(file, import.meta.url)))
const overview = pages.get("index.md")
const summary = `# glitch guide\n\n> ${overview.description}\n`
const indexLink = page => `- [${page.title.replace(/[\\[\]]/g, "\\$&")}](${page.url}): ${page.description}`
await emit("llms.txt", `${summary}\n## Pages\n\n${ordered.map(indexLink).join("\n")}\n`)
await emit("llms-full.txt", `${summary}\n${ordered.map(page =>
  `## ${page.title}\n\n${page.description}\n\nPage: ${page.url}\n\n${page.body}`).join("\n\n---\n\n")}\n`)
await emit("search.json", JSON.stringify(ordered.map(({ title, description, body, url }) => ({ title, description, body, url }))))
console.log(`Built and checked ${ordered.length} guide pages`)
