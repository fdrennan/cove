# Chaos Lab · __HOST__
The Lorenz system solved in NumPy as you watch: two runs start a hair apart,
part ways, and the gap between them is plotted on a log scale - the butterfly
effect, measured. A Dash app on its own server. The same experiment, step for
step (h = 0.005, the same start on the attractor), is Cove's R Shiny and Rust
Chaos Lab, so the three can be read side by side.

## Files
- app.py - lorenz() and rk4(), the layout, the two callbacks (controls, and
  the clock's tick), /health, and how it is served
- app.env, build.sh, up.sh, down.sh, run.sh, env.sh - how the app is checked,
  started and stopped

## How a frame works
The page keeps the state (a dcc.Store: the two points and the clock). Each
tick of the dcc.Interval sends it to the server, which advances both runs and
returns only the new stretch of each (the chart's extendData, capped at 2,500
points a run), so a frame is a few kilobytes however long it has run.

## Seeing a change
Dash's hot reload refreshes the page on every save and its reloader restarts the server. Flask's debugger stays off: it runs code typed in the browser.
Packages come from the stack: env/Python/3.13.15 (`ml env/Python/3.13.15`); APP_NEEDS in app.env names them, and env.sh refuses to start without them.
Logging: log.py (from log import log), one format across languages; LOG_LEVEL=DEBUG for more.

## Paths nginx keeps for itself
A request to /vendor/, /images/, /css/, /javascript/, /shared/, /sites/,
/uploads/, /videos/ or /domains/ never reaches this app on the web, though it works
on 127.0.0.1.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.
