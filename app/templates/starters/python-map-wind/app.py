"""__HOST__: Wind Farm Siting - where do the turbines go, and what do they make?

A 120 km square of the Texas panhandle with a wind field: the mean wind speed
at hub height in each 3 km cell, stronger on the ridges. Wind at a site is not
its mean: it follows a Weibull distribution (shape k = 2 here, the usual
inland figure), and a turbine's power curve turns each speed into power - from
cut-in at 3 m/s, as the cube of the speed up to rated power at 12 m/s, held
there, and nothing past cut-out at 25 m/s. Their product, integrated, is the
turbine's mean power; over the year, its energy.

Turbines go into the best cells one by one, never closer than the spacing you
set, and never inside a town's or a wildlife reserve's setback. Energy
companies screen sites this way before measuring a single mast.

Streamlit runs this file again on every widget change; run.sh started it.
"""
import math

import numpy as np
import pandas as pd
import pydeck as pdk
import streamlit as st

from log import log

st.set_page_config(page_title="__HOST__", layout="wide")
if "logged" not in st.session_state:
    st.session_state.logged = True
    log.info("session opened")

CENTER = (35.20, -101.83)  # Amarillo
KM_LAT = 111.32
KM_LNG = 111.32 * math.cos(math.radians(CENTER[0]))
CELL_KM = 3.0
N = 40  # cells a side: 120 km
HOURS = 8760
HOME_MWH = 10.5  # a US home's electricity in a year
CO2_T_PER_MWH = 0.39  # what the grid's average megawatt-hour emits

# Places nothing may be built near: (name, km east, km north, radius km).
EXCLUDED = [("Town", 0.0, 0.0, 9.0), ("Wildlife reserve", 28.0, -22.0, 12.0), ("Town", -38.0, 30.0, 6.0)]


@st.cache_data
def wind_field():
    """Mean hub-height wind speed (m/s) per cell: a base, a gentle rise to the
    north-west, and three ridges. Seeded - the same field every run."""
    xs = (np.arange(N) - N / 2 + 0.5) * CELL_KM
    x, y = np.meshgrid(xs, xs)
    rng = np.random.default_rng(7)
    v = 7.0 + 0.012 * (y - x)
    for cx, cy, s, h in [(-25, 10, 14, 1.6), (30, 25, 10, 1.3), (-5, -35, 18, 1.1)]:
        v += h * np.exp(-((x - cx) ** 2 + (y - cy) ** 2) / (2 * s**2))
    v += rng.normal(0, 0.12, v.shape)
    return pd.DataFrame({"x": x.ravel(), "y": y.ravel(), "mean": v.ravel()})


def power_curve(v, rated_mw):
    """MW at wind speed v: cubic from cut-in to rated, flat, off past cut-out."""
    p = rated_mw * (v**3 - 3**3) / (12**3 - 3**3)
    p = np.where(v < 3, 0, p)
    p = np.where(v >= 12, rated_mw, p)
    return np.where(v >= 25, 0, p)


def mean_power(mean_speed, rated_mw, k=2.0):
    """E[P] over a Weibull wind of this mean: integrated on a 0.1 m/s grid."""
    v = np.arange(0.05, 30, 0.1)
    c = mean_speed / math.gamma(1 + 1 / k)
    pdf = (k / c[:, None]) * (v / c[:, None]) ** (k - 1) * np.exp(-((v / c[:, None]) ** k))
    return (pdf * power_curve(v, rated_mw)).sum(axis=1) * 0.1


def site(field, count, spacing_km, setback_km, rated_mw):
    """The best cells, greedily, kept `spacing_km` apart and out of every setback."""
    ok = np.ones(len(field), bool)
    for _, ex, ey, r in EXCLUDED:
        ok &= np.hypot(field.x - ex, field.y - ey) > r + setback_km
    order = field[ok].sort_values("mean", ascending=False)
    chosen = []
    for row in order.itertuples():
        if all(math.hypot(row.x - cx, row.y - cy) >= spacing_km for cx, cy in chosen):
            chosen.append((row.x, row.y))
            if len(chosen) == count:
                break
    t = pd.DataFrame(chosen, columns=["x", "y"]).merge(field, on=["x", "y"])
    t["mw"] = mean_power(t["mean"].to_numpy(), rated_mw)
    return t, ok


def lat(y):
    return CENTER[0] + y / KM_LAT


def lng(x):
    return CENTER[1] + x / KM_LNG


with st.sidebar:
    st.title("Wind Farm Siting")
    count = st.slider("Turbines", 5, 150, 60, 5)
    rated = st.select_slider("Turbine size, MW", [2.0, 2.5, 3.0, 3.4, 4.2, 5.0, 6.0], 3.4)
    spacing = st.slider("Spacing between turbines, km", 0.6, 6.0, 1.5, 0.1, help="Five to nine rotor diameters is usual.")
    setback = st.slider("Extra setback from towns and the reserve, km", 0.0, 10.0, 2.0, 0.5)
    losses = st.slider("Wake and electrical losses, %", 0, 25, 12)

field = wind_field()
turbines, allowed = site(field, count, spacing, setback, rated)
mwh = turbines.mw.sum() * HOURS * (1 - losses / 100)
capacity = len(turbines) * rated
cf = mwh / (capacity * HOURS) if capacity else 0.0
log.info("sited %d turbines: %.0f GWh a year, capacity factor %.1f%%", len(turbines), mwh / 1000, 100 * cf)

a, b, c, d = st.columns(4)
a.metric("Installed", f"{capacity:,.0f} MW", f"{len(turbines)} turbines")
b.metric("Energy a year", f"{mwh / 1000:,.0f} GWh")
c.metric("Capacity factor", f"{100 * cf:.1f}%")
d.metric("Homes powered", f"{mwh / HOME_MWH:,.0f}", f"{mwh * CO2_T_PER_MWH / 1000:,.0f} kt CO₂ avoided")

cells = field.assign(lat=lat(field.y), lng=lng(field.x), allowed=allowed)
lo, hi = cells["mean"].min(), cells["mean"].max()
t = (cells["mean"] - lo) / (hi - lo)
cells["color"] = [[int(40 + 215 * v), int(120 + 60 * (1 - v)), int(220 * (1 - v)), 120 if ok else 40] for v, ok in zip(t, allowed)]
cells["label"] = [f"{m:.1f} m/s mean" for m in cells["mean"]]
turbines = turbines.assign(lat=lat(turbines.y), lng=lng(turbines.x), label=[f"{m:.1f} m/s · {p:.2f} MW mean" for m, p in zip(turbines["mean"], turbines.mw)])
zones = pd.DataFrame([{"name": n, "lat": lat(y), "lng": lng(x), "r": (r + setback) * 1000, "label": f"{n}: no turbines within {r + setback:.0f} km"} for n, x, y, r in EXCLUDED])

st.pydeck_chart(
    pdk.Deck(
        map_style=None,
        initial_view_state=pdk.ViewState(latitude=CENTER[0], longitude=CENTER[1], zoom=7.4, pitch=40),
        layers=[
            pdk.Layer("GridCellLayer", cells, get_position=["lng", "lat"], cell_size=CELL_KM * 1000 * 0.92, get_fill_color="color", get_elevation="mean", elevation_scale=0, pickable=True),
            pdk.Layer("ScatterplotLayer", zones, get_position=["lng", "lat"], get_radius="r", get_fill_color=[200, 40, 40, 40], get_line_color=[200, 40, 40, 200], stroked=True, line_width_min_pixels=2, pickable=True),
            pdk.Layer("ColumnLayer", turbines, get_position=["lng", "lat"], radius=500, get_elevation="mw", elevation_scale=4000, get_fill_color=[255, 255, 255, 230], extruded=True, pickable=True),
        ],
        tooltip={"text": "{label}"},
    ),
    height=620,
)
st.caption("Cell colour: mean wind speed at hub height, blue slow to orange fast. White columns: turbines, as tall as their mean output. Red rings: setbacks.")
