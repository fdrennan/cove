# Ambulance Reach · __HOST__
Where should a city's ambulances wait? 6,000 households in twelve
neighbourhoods around Denver (seeded, so the same city every run). An
ambulance drives at urban speed along streets 1.3 times the straight line; a
household is reached when its nearest station gets there within the target
time. Click the map to add a station, click one to remove it, or press "Best
next station" for the spot that reaches the most households not yet reached.
Healthcare and emergency services plan coverage this way.

A Shiny app on its own server: `app.R` holds the city, the coverage maths
(`minutes_to_nearest`, `best_next`), `ui` and `server`, served by
`shiny::runApp` on the port in `.cove/app.env`, with R, shiny and leaflet from
the ndexr stack. Map tiles come from OpenStreetMap.

## Files
- app.R - the whole app
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

Logging: r/log.r (log$log_info, log_fn in every ui_/server_), one format across languages; LOG_LEVEL=DEBUG for more.
