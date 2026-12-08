// Load every page module the way the browser will, through the page's own
// import map, so an import of a name a package does not export, or a
// component that throws while it is being defined, fails the build here
// instead of leaving a blank page (2026-12-08: an agent's App.ts passed
// `node --check` and the page stayed empty). main.js is left out: it mounts
// into the document, which exists only in a browser.
//
//   node scripts/load-check.mjs static/index.html static/js
import { readFileSync, readdirSync } from "node:fs"
import { register } from "node:module"
import { dirname, join, resolve } from "node:path"
import { pathToFileURL } from "node:url"

const [page, dir] = process.argv.slice(2)
const html = readFileSync(page, "utf8")
const map = JSON.parse(html.match(/<script type="importmap">([\s\S]*?)<\/script>/)?.[1] ?? '{"imports":{}}').imports
// The page is served from the project root, so "./static/vendor/..." is
// relative to the folder above static/.
const root = resolve(dirname(page), "..")
const imports = Object.fromEntries(Object.entries(map).map(([k, v]) => [k, pathToFileURL(resolve(root, v)).href]))
const hook = `const m = ${JSON.stringify(imports)};
export async function resolve(s, c, next) { return s in m ? { url: m[s], shortCircuit: true } : next(s, c) }`
register(`data:text/javascript,${encodeURIComponent(hook)}`)

let failed = 0
const files = readdirSync(dir).filter((f) => f.endsWith(".js") && f !== "main.js").sort()
for (const f of files) {
  try {
    await import(pathToFileURL(join(resolve(dir), f)).href)
  } catch (e) {
    failed++
    // Where in the app's own code it broke: the vendored packages' frames
    // say nothing the app can change.
    const at = String(e?.stack ?? "").split("\n").filter((l) => l.includes("/static/js/")).slice(0, 2).map((l) => l.trim().replace(/file:\/\/\S*?\/static\/js\//, "static/js/"))
    console.error(`load-check: ${join(dir, f)}: ${e?.message ?? e}${at.length ? "\n  " + at.join("\n  ") : "\n  (thrown inside @effect/ui while this module defined its components: check each call in it against docs/effect-ui.md)"}`)
  }
}
if (failed) process.exit(1)
console.log(`load-check: ${files.length} modules load`)
