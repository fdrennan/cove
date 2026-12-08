# Blank · __HOST__
A blank HTML, CSS and JavaScript site started in Cove: no framework, no npm,
nothing to compile. The browser runs the files as they are written.
Whatever this project is told to become replaces it. Once it has a purpose,
change this file's first line from "Blank" to its name and rewrite this paragraph.

## Files
- static/index.html - the page
- static/style.css - its styles
- static/app.js - its script (plain JavaScript, no modules to bundle)
- static/live.js - reloads the page when a file changes; keep it
- server.js - serves static/ with Node's standard library; the ROUTES table is
  where an API goes if the page ever needs one
- app.env, build.sh, up.sh, down.sh, run.sh, env.sh - how the app is checked,
  started and stopped

Keep it vanilla: no frameworks or build tools unless the person asks for them.
More pages are more .html files in static/, linked as /static/<name>.html.

## Seeing a change
Saves in static/ show within a second. server.js restarts itself when saved.

## Paths nginx keeps for itself
A request to /vendor/, /images/, /css/, /javascript/, /shared/, /sites/,
/uploads/, /videos/ or /domains/ never reaches this app on the web, though it works
on 127.0.0.1. Serve assets under /static/.

## Logging
log.js (`const log = require('./log')`) in server.js, one format across languages;
LOG_LEVEL=DEBUG for more.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.
