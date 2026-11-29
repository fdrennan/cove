# Delivery Routes · __HOST__
One van leaves a London depot, visits every stop and comes back: the
travelling salesman problem. The server finds a round the way logistics
software starts: nearest neighbour (drive to the closest stop not yet
visited), then 2-opt (uncross any two legs, until no swap shortens the round).
Distances are great-circle kilometres times 1.35 for city streets; the round's
time adds the minutes spent at each stop, and a round past one shift says it
needs a second van. Click the map to add a stop, drag the depot, or scatter
new stops around six high streets.

A Node.js app on its own server, standard library only (no npm). The map is
Leaflet 1.3.1, kept in static/vendor/leaflet (BSD-2, its LICENSE beside it);
tiles come from OpenStreetMap.

## Files
- server.js - the routing (km, nearestNeighbour, twoOpt, solve), POST
  /api/solve, /health, and the static files
- static/index.html, app.js, style.css - the page; live.js reloads it on save
- static/vendor/leaflet/ - the map library
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

The page asks with relative paths (api/solve, __live), so it works at / and
behind Cove's /port/<n>/.

Logging: log.js (log.info, log.request), one format across languages; LOG_LEVEL=DEBUG for more.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.
