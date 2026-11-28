# Wind Farm Siting · __HOST__
Where do the turbines go, and what do they make? A 120 km square of the Texas
panhandle with a seeded wind field (mean hub-height speed per 3 km cell,
stronger on three ridges). Wind at a site follows a Weibull distribution
(k = 2); a turbine's power curve (cut-in 3 m/s, cubic to rated at 12 m/s, off
past 25) turns it into power, and the two integrated give each turbine's mean
output and the farm's energy, capacity factor, homes powered and CO₂ avoided.
Turbines go into the best cells greedily, kept apart by the spacing you set and
out of towns' and a wildlife reserve's setbacks. The energy industry screens
sites this way before measuring a mast.

A Streamlit app on its own server, the map drawn by pydeck (deck.gl) on
Streamlit's basemap.

## Files
- app.py - the wind field, power curve, Weibull integral, siting, and the page
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

## Seeing a change
Streamlit reruns the script on every save and every widget change.
Packages come from the stack: env/Python/3.13.15 (`ml env/Python/3.13.15`); APP_NEEDS in app.env names them, and env.sh refuses to start without them.
Logging: log.py (from log import log), one format across languages; LOG_LEVEL=DEBUG for more.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.
