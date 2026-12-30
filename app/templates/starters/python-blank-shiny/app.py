"""__HOST__: a blank Shiny for Python app. A save restarts it and reloads the page."""
import numpy as np
from shiny import App, reactive, render, ui

from log import log

# When the server restarts after a save, reload the open page once it answers.
RELOAD = """
$(document).on("shiny:disconnected", function () {
  var again = setInterval(function () {
    fetch(location.href, { cache: "no-store" }).then(function (r) {
      if (r.ok) { clearInterval(again); location.reload(); }
    }).catch(function () {});
  }, 700);
});
"""

app_ui = ui.page_fluid(
    ui.h1("__HOST__", class_="h3 mt-3"),
    ui.p("A blank Shiny for Python app, running. Save a file and it shows here."),
    ui.input_slider("n", "Points", min=10, max=1000, value=200, step=10),
    ui.output_text("summary"),
    ui.tags.script(RELOAD),
    title="__HOST__",
    lang="en",
)


def server(input, output, session):
    log.info("session opened")

    @reactive.calc
    def draws():
        return np.random.default_rng(1).normal(size=input.n())

    @render.text
    def summary():
        x = draws()
        return f"{x.size} draws: mean {x.mean():.3f}, sd {x.std(ddof=1):.3f}"


app = App(app_ui, server)
