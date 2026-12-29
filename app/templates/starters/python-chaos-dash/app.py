"""__HOST__: Chaos Lab in Dash - the Lorenz system solved in NumPy as you
watch, two runs a hair apart parting ways, the butterfly effect measured.

The same experiment as Cove's R Shiny and Rust starters, step for step:

    dx/dt = sigma (y - x)   dy/dt = x (rho - z) - y   dz/dt = x y - beta z

Lorenz's 1963 model of air heated from below. Two runs start 10^gap apart; the
lower plot is the distance between them on a log scale - a straight climb is
exponential divergence, until it saturates at the attractor's size.

The page holds the state (a dcc.Store: two points, a clock); each tick of the
dcc.Interval advances it on the server and appends the new stretch of each
run to the chart (extendData), so a frame sends a few kilobytes, not the
whole trail.
"""
import os

import numpy as np
import plotly.graph_objects as go
from dash import Dash, Input, Output, State, ctx, dcc, html, no_update
from dash.exceptions import DependencyException
from flask import request

# Importing log configures the root logger, so werkzeug's line per request
# comes out in the same format, as [request].
from log import log

H = 0.005  # step size, as in the R and Rust labs
TRAIL = 2500  # points of each run kept on screen
TICK_MS = 150
RUNS = ("#5AC8FA", "#FF9650")
GAP = "#F0DC78"
LORENZ = dict(sigma=10.0, rho=28.0, beta=8.0 / 3.0)


def lorenz(s, sigma, rho, beta):
    """The field for every run at once: `s` is 3 x n (x, y, z down, a run per column)."""
    return np.array([sigma * (s[1] - s[0]), s[0] * (rho - s[2]) - s[1], s[0] * s[1] - beta * s[2]])


def rk4(s, p, h):
    """One classical Runge-Kutta step of size h."""
    k1 = lorenz(s, **p)
    k2 = lorenz(s + h / 2 * k1, **p)
    k3 = lorenz(s + h / 2 * k2, **p)
    k4 = lorenz(s + h * k3, **p)
    return s + h / 6 * (k1 + 2 * k2 + 2 * k3 + k4)


def on_attractor():
    """Where the runs start: 20 time units from (1, 1, 1) at Lorenz's values,
    already on the attractor, so they part within seconds rather than
    spending the first ten in one slow spiral."""
    s = np.array([[1.0], [1.0], [1.0]])
    for _ in range(4000):
        s = rk4(s, LORENZ, H)
    return s[:, 0]


START = on_attractor()


def fresh(gap_exp):
    a = START.copy()
    b = START + np.array([10.0**gap_exp, 0, 0])
    return {"a": a.tolist(), "b": b.tolist(), "t": 0.0, "running": False}


def empty_figures():
    stage = go.Figure(
        [go.Scatter(x=[], y=[], mode="lines", line=dict(color=c, width=1.6), name=f"run {i + 1}") for i, c in enumerate(RUNS)],
        layout=go.Layout(
            paper_bgcolor="rgba(0,0,0,0)", plot_bgcolor="rgba(0,0,0,0)", margin=dict(l=0, r=0, t=0, b=0), showlegend=False,
            xaxis=dict(range=[-25, 25], visible=False), yaxis=dict(range=[0, 52], visible=False, scaleanchor="x"), uirevision="stage",
        ),
    )
    gaps = go.Figure(
        [go.Scatter(x=[], y=[], mode="lines", line=dict(color=GAP, width=2))],
        layout=go.Layout(
            paper_bgcolor="rgba(0,0,0,0)", plot_bgcolor="rgba(0,0,0,0)", margin=dict(l=40, r=8, t=24, b=24), font=dict(color="#c8ccd4", size=11),
            title=dict(text="how far apart the runs are, log10", x=0, font=dict(size=12)), yaxis=dict(range=[-12.5, 2], gridcolor="#2a2f3a"),
            xaxis=dict(gridcolor="#2a2f3a"), uirevision="gaps",
        ),
    )
    return stage, gaps


def slider(id_, label, lo, hi, value, step):
    return html.Div([html.Label(label, htmlFor=id_), dcc.Slider(lo, hi, step, value=value, id=id_, marks=None, tooltip={"placement": "bottom"})])


stage0, gaps0 = empty_figures()
app = Dash(__name__, title="__HOST__")
server = app.server

app.layout = html.Main(
    className="stage",
    children=[
        dcc.Graph(id="stage", figure=stage0, config={"displayModeBar": False}, className="stage-plot-full"),
        html.Div(dcc.Graph(id="gaps", figure=gaps0, config={"displayModeBar": False}, style={"height": "150px"}), className="glass stage-gaps"),
        html.Details(
            open=True,
            className="glass stage-card",
            children=[
                html.Summary("Chaos Lab"),
                html.P("Two runs of the Lorenz system start a hair apart. Move a slider and watch them part."),
                slider("sigma", "σ  how fast the air turns over", 0.1, 30, 10, 0.1),
                slider("rho", "ρ  how hard it is heated", 0.1, 60, 28, 0.1),
                slider("beta", "β  the cell's shape", 0.1, 8, 2.67, 0.01),
                slider("speed", "Speed, steps per frame", 5, 120, 80, 5),
                slider("gap", "Starting gap, 10^x", -12, -1, -6, 1),
                html.Div([html.Button("Start", id="run", className="primary"), html.Button("Reset", id="reset"), html.Button("Lorenz's values", id="classic")], className="buttons"),
                html.P(id="readout", className="mono"),
            ],
        ),
        dcc.Store(id="state", data=fresh(-6)),
        dcc.Interval(id="clock", interval=TICK_MS, disabled=True),
    ],
)


@app.callback(
    Output("state", "data", allow_duplicate=True),
    Output("clock", "disabled"),
    Output("run", "children"),
    Output("stage", "figure"),
    Output("gaps", "figure"),
    Output("sigma", "value"),
    Output("rho", "value"),
    Output("beta", "value"),
    Input("run", "n_clicks"),
    Input("reset", "n_clicks"),
    Input("classic", "n_clicks"),
    Input("gap", "value"),
    State("state", "data"),
    prevent_initial_call=True,
)
def controls(_run, _reset, _classic, gap, st):
    """Start/Pause flips the clock; Reset, a new gap or Lorenz's values start both runs again."""
    which = ctx.triggered_id
    if which == "run":
        st["running"] = not st["running"]
        log.info("chaos: %s", "running" if st["running"] else "paused")
        return st, not st["running"], "Pause" if st["running"] else "Run", no_update, no_update, no_update, no_update, no_update
    new = fresh(gap)
    new["running"] = st["running"]
    stage, gaps = empty_figures()
    log.info("chaos: reset (%s), gap 1e%s", which, gap)
    if which == "classic":
        return new, no_update, no_update, stage, gaps, 10, 28, 2.67
    return new, no_update, no_update, stage, gaps, no_update, no_update, no_update


@app.callback(
    Output("state", "data"),
    Output("stage", "extendData"),
    Output("gaps", "extendData"),
    Output("readout", "children"),
    Input("clock", "n_intervals"),
    State("state", "data"),
    State("sigma", "value"),
    State("rho", "value"),
    State("beta", "value"),
    State("speed", "value"),
    prevent_initial_call=True,
)
def tick(_n, st, sigma, rho, beta, speed):
    """One frame: both runs advance `speed` steps together."""
    p = dict(sigma=sigma, rho=rho, beta=beta)
    s = np.array([st["a"], st["b"]]).T
    path = np.empty((speed, 3, 2))
    for i in range(speed):
        s = rk4(s, p, H)
        path[i] = s
    t = st["t"] + speed * H
    gap = float(np.log10(max(np.linalg.norm(s[:, 0] - s[:, 1]), 1e-16)))
    st.update(a=s[:, 0].tolist(), b=s[:, 1].tolist(), t=t)
    stage = ({"x": [path[:, 0, 0].tolist(), path[:, 0, 1].tolist()], "y": [path[:, 2, 0].tolist(), path[:, 2, 1].tolist()]}, [0, 1], TRAIL)
    gaps = ({"x": [[t]], "y": [[gap]]}, [0], 3000)
    return st, stage, gaps, f"t = {t:.1f}   gap = {10**gap:.3g}"


@server.get("/health")
def health():
    return {"ok": True}


# A browser's developer tools ask for the source maps Dash names in its scripts
# but does not ship. Dash raises, which Flask answers 500; the file is not there.
@server.errorhandler(DependencyException)
@server.errorhandler(FileNotFoundError)
def missing_component_file(err):
    if not request.path.startswith("/_dash-component-suites/"):
        raise err
    return "not found", 404


# The attractor fills the window; the controls float over it in a card that
# folds to its title (a <details>: no script), and the gap plot sits in a
# corner. On a phone the card goes along the bottom.
app.index_string = """<!DOCTYPE html>
<html><head>{%metas%}<title>{%title%}</title>{%favicon%}{%css%}
<style>
html, body { margin: 0; height: 100%; background: #04050a; color: #e6e9ef; font-family: system-ui, sans-serif; }
.stage { position: relative; height: 100vh; overflow: hidden;
  background: radial-gradient(ellipse at 50% 35%, #16203d 0%, #090c16 55%, #04050a 100%); }
.stage-plot-full { position: absolute; inset: 0; height: 100%; }
.glass { background: rgba(10, 13, 22, 0.78); border: 1px solid rgba(255, 255, 255, 0.10); border-radius: 14px; backdrop-filter: blur(8px); }
.stage-card { position: absolute; top: 16px; right: 16px; width: 340px; max-height: calc(100% - 32px); overflow: auto; padding: 12px 16px; }
.stage-card summary { font-size: 1.15rem; font-weight: 600; cursor: pointer; }
.stage-card label { font-size: 0.9rem; }
.stage-gaps { position: absolute; left: 16px; bottom: 16px; width: min(460px, 40%); padding: 6px; }
.buttons { display: flex; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
.buttons button { background: transparent; color: #e6e9ef; border: 1px solid rgba(255,255,255,0.35); border-radius: 6px; padding: 4px 12px; cursor: pointer; }
.buttons button.primary { background: #3b82f6; border-color: #3b82f6; }
.mono { font-family: ui-monospace, monospace; margin: 0; }
@media (max-width: 760px) {
  .stage-card { top: auto; bottom: 12px; left: 12px; right: 12px; width: auto; max-height: 42%; }
  .stage-gaps { top: 10px; bottom: auto; left: 10px; right: 10px; width: auto; }
}
</style></head>
<body>{%app_entry%}<footer>{%config%}{%scripts%}{%renderer%}</footer>
<script>if (window.innerWidth < 760) document.addEventListener('DOMContentLoaded', function () { setTimeout(function () { document.querySelectorAll('.stage-card').forEach(function (d) { d.open = false; }); }, 500); });</script>
</body></html>"""


if __name__ == "__main__":
    # The reloader runs this file twice: a watcher, and the server it restarts on
    # each save (WERKZEUG_RUN_MAIN set). The server says it is starting.
    if os.environ.get("WERKZEUG_RUN_MAIN") == "true":
        log.info("__HOST__: Chaos Lab starting on 127.0.0.1:%s", os.environ.get("PORT"))
    # debug=False: Flask's debugger runs code typed in the browser, and nginx
    # puts this on the web. Hot reload (the page) and the reloader (the
    # server) are what a save needs, without it.
    app.run(host="127.0.0.1", port=int(os.environ["PORT"]), debug=False, dev_tools_hot_reload=True, use_reloader=True, reloader_type="stat")
