#!/usr/bin/env bash
# Serve __HOST__ on 127.0.0.1:$PORT (APP_PORT in app.env), in the foreground.
# up.sh runs this in the background. The app is at /app; / sends you there.
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

# The browser's websocket comes from the site's address through nginx, which
# decides who reaches this server; the server itself listens on 127.0.0.1.
printf '%s INFO    [app] __HOST__: HTML site starting on 127.0.0.1:%s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" "$PORT"
exec node -e '
  const http = require("node:http");
  const fs = require("node:fs");
  const path = require("node:path");
  const log = require("./log");
  const PORT = Number(process.env.PORT);
  const STATIC = path.join(__dirname, ".");
  const TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".jpg": "image/jpeg"
  };
  function send(res, status, body, type = "application/json") {
    const buf = Buffer.isBuffer(body) ? body : Buffer.from(typeof body === "string" ? body : JSON.stringify(body));
    res.writeHead(status, { "content-type": type, "content-length": buf.length, "cache-control": "no-cache" });
    res.end(buf);
  }
  http.createServer((req, res) => {
    log.request(req, res);
    const url = new URL(req.url, "http://localhost");
    const rel = url.pathname === "/" ? "index.html" : decodeURIComponent(url.pathname).replace(/^\/+/, "").replace(/^static\//, "");
    const file = path.resolve(STATIC, rel);
    if (!file.startsWith(STATIC + path.sep)) return send(res, 403, { error: "forbidden" });
    fs.readFile(file, (err, buf) => (err ? send(res, 404, { error: "not found" }) : send(res, 200, buf, TYPES[path.extname(file)] || "application/octet-stream")));
  }).listen(PORT, "127.0.0.1", () => log.info("__HOST__: site serving on 127.0.0.1:" + PORT));
'
