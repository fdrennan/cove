# Quake Watch · __HOST__
Every earthquake the US Geological Survey located worldwide - today, this
week, or the last 30 days from M2.5 - on a map, sized by magnitude and
coloured by depth, with one of seismology's oldest laws fitted to them:
Gutenberg-Richter, log10 N(>= M) = a - b M. The server finds the magnitude of
completeness (maximum curvature: the dense US networks', around M2) and fits b
by Aki's maximum likelihood, with its error, from M4.5 - where the whole world
is complete; from the networks' Mc a week gave b = 0.49 and 41 M8 a year,
from M4.5 30 days give b = 1.05 +/- 0.05 and about one, as the record has it - and turns the fit into how many quakes of M5, 6, 7 and 8 a year it
expects worldwide - the rate insurers and civil engineers start from.

A Julia app on its own server (HTTP.jl, JSON3, Statistics). The feed is
fetched at most every five minutes, so it needs the internet. The map is
Leaflet 1.3.1, kept in static/vendor/leaflet (BSD-2, its LICENSE beside it);
tiles come from OpenStreetMap.

## Files
- server.jl - the feed (quakes), the fit (gutenberg_richter), GET
  /api/quakes?feed=day|week|month, /health, and the static files
- static/index.html, app.js, style.css - the page and the fit's chart; live.js
  reloads it on save
- static/vendor/leaflet/ - the map library
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

The page asks with relative paths (api/quakes, __live), so it works at / and
behind Cove's /port/<n>/.

Logging: log.jl (Log.info, Log.request), one format across languages; LOG_LEVEL=DEBUG for more.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.
