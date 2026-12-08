// look URL [SCREENSHOT.png]
//
// Opens URL in a headless browser the way a visitor would and says what it
// shows: the visible text, every browser error, and a screenshot to look at.
// Exits 1 when the page has errors or shows nothing, so "done" can be
// checked, not assumed (operator, 2026-12-08: the local models "need to be
// able to know how to check their work by looking at the live site").
//
// Chrome comes from the stack (chrome-headless-shell), driven over its
// DevTools protocol with node's own WebSocket. Two things this box taught:
// - --password-store=basic: without it Chrome waits for the desktop keyring
//   over D-Bus ("Socket name too long" here) before its first request, and
//   every http page hung blank (--dump-dom, screenshots) from 2026-12-04.
// - Page.navigate is sent, not awaited: its reply can lag the load event.
//
// LOOK_RESOLVE (Chrome's --host-resolver-rules, "MAP host 127.0.0.1") opens a
// site by its own name through this computer's nginx: what a visitor gets,
// nginx and its gate included, without the public tunnel (4.0 s against
// 21.7 s for geyser-lab.apps.ndexr.io, 2026-12-08).
import { spawn } from "node:child_process"
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join, resolve } from "node:path"

const [url, png = join(tmpdir(), `look-${process.pid}.png`)] = process.argv.slice(2)
if (!url) {
  console.error("usage: look URL [SCREENSHOT.png]")
  process.exit(2)
}
const profile = mkdtempSync(join(tmpdir(), "look-profile-"))
const port = 9400 + Math.floor(Math.random() * 2000)
const chrome = spawn("chrome-headless-shell", [
  "--no-sandbox", "--disable-gpu", "--password-store=basic", "--use-mock-keychain",
  `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, "--window-size=1280,900",
  ...(process.env.LOOK_RESOLVE ? [`--host-resolver-rules=${process.env.LOOK_RESOLVE}`] : []), "about:blank",
], { stdio: "ignore" })
// Chrome writes into its profile until it has exited, so the profile is
// removed after that, and a removal that still fails is ignored: on
// 2026-12-08 rmSync threw ENOTEMPTY after a clean look, the script exited 1,
// and Cove told the model a working page was broken, twice.
const quit = (code) => {
  const done = () => {
    try { rmSync(profile, { recursive: true, force: true, maxRetries: 3 }) } catch {}
    process.exit(code)
  }
  if (chrome.exitCode !== null) return done()
  chrome.once("exit", done)
  chrome.kill()
  setTimeout(done, 3000).unref()
}
setTimeout(() => {
  console.log(`look: ${url} did not finish loading within 90 s`)
  quit(1)
}, 90000).unref()

let targets
for (let i = 0; i < 75 && !targets; i++) {
  await new Promise((r) => setTimeout(r, 200))
  targets = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(1000) }).then((r) => r.json()).catch(() => undefined)
}
if (!targets) {
  console.log("look: the browser did not start (chrome-headless-shell)")
  quit(2)
}
const sock = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl)
await new Promise((ok) => sock.addEventListener("open", ok))

let id = 0
const waiting = new Map()
const errors = []
let status
let loaded
const load = new Promise((ok) => (loaded = ok))
sock.addEventListener("message", (e) => {
  const m = JSON.parse(e.data)
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m.result ?? {})
    waiting.delete(m.id)
  }
  const p = m.params ?? {}
  if (m.method === "Page.loadEventFired") loaded()
  // Sent to another site (a sign-in gate's 302): say so at once, not after
  // loading that site too (exec.ndexr.io -> console.ndexr.io timed out at 45 s).
  if (m.method === "Network.requestWillBeSent" && p.type === "Document" && p.redirectResponse && new URL(p.request.url).host !== new URL(url).host) {
    console.log(`look: ${url} sent the browser to ${p.request.url} (it needs a sign-in), so its page was not looked at`)
    quit(2)
  }
  if (m.method === "Network.responseReceived" && p.type === "Document" && status === undefined) status = p.response.status
  if (m.method === "Network.responseReceived" && p.response.status >= 400) errors.push(`${p.response.status} for ${p.response.url}`)
  if (m.method === "Network.loadingFailed" && !p.canceled) errors.push(`could not load ${p.type ?? "a file"}: ${p.errorText}`)
  if (m.method === "Runtime.exceptionThrown") errors.push(p.exceptionDetails.exception?.description?.split("\n")[0] ?? p.exceptionDetails.text)
  if (m.method === "Runtime.consoleAPICalled" && p.type === "error") errors.push(p.args.map((a) => a.value ?? a.description).join(" "))
})
const send = (method, params = {}) => new Promise((ok) => {
  waiting.set(++id, ok)
  sock.send(JSON.stringify({ id, method, params }))
})

for (const d of ["Page", "Runtime", "Network"]) await send(`${d}.enable`)
const t0 = Date.now()
send("Page.navigate", { url })
await Promise.race([load, new Promise((r) => setTimeout(r, 20000))])
// 503 is "not up yet": a cell that is starting answers with its own page and
// that status (adam.ndexr.io, 2026-12-08). Load again for up to 40 s before
// judging, as a person waits, so a cold start is not called broken.
for (let i = 0; status === 503 && i < 8; i++) {
  await new Promise((r) => setTimeout(r, 5000))
  status = undefined
  errors.length = 0
  send("Page.navigate", { url })
  await Promise.race([new Promise((ok) => (loaded = ok)), new Promise((r) => setTimeout(r, 20000))])
}
// An app that renders after load (Shiny, Effect UI, React) gets a moment.
await new Promise((r) => setTimeout(r, 3000))
const text = ((await send("Runtime.evaluate", { expression: "document.body ? document.body.innerText : ''", returnByValue: true })).result?.value ?? "").trim()
const shot = await send("Page.captureScreenshot", { format: "png" })
if (shot.data) mkdirSync(dirname(resolve(png)), { recursive: true }), writeFileSync(png, Buffer.from(shot.data, "base64"))

// A page that sent the browser to another site (a sign-in) is not this
// site's page: say so and exit 2, nothing looked at, rather than have a model
// "fix" a login form.
const at = (await send("Runtime.evaluate", { expression: "location.href", returnByValue: true })).result?.value ?? url
if (new URL(at).host !== new URL(url).host) {
  console.log(`look: ${url} sent the browser to ${at} (it needs a sign-in), so its page was not looked at`)
  quit(2)
  await new Promise(() => {})
}
const lines = text.split("\n").map((l) => l.trim()).filter(Boolean)
const unique = [...new Set(errors)]
console.log(`Page: ${url} (status ${status ?? "none"}, loaded in ${((Date.now() - t0) / 1000).toFixed(1)} s)`)
if (shot.data) console.log(`Screenshot: ${resolve(png)} - open it with your read tool to see the page`)
console.log(lines.length ? `Text on the page (${lines.length} lines):\n${lines.slice(0, 60).map((l) => `  ${l.slice(0, 200)}`).join("\n")}${lines.length > 60 ? "\n  ..." : ""}` : "Text on the page: none - the page is blank")
console.log(unique.length ? `Browser errors (${unique.length}):\n${unique.slice(0, 15).map((e) => `  ${e.slice(0, 300)}`).join("\n")}` : "Browser errors: none")
quit(lines.length && !unique.length && (status ?? 200) < 400 ? 0 : 1)
