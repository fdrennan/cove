# __HOST__ - Ambulance Reach: where should the ambulances wait?
#
# A city of 6,000 households in neighbourhoods of different sizes. Each
# station sends an ambulance at urban speed along streets about 1.3 times
# longer than the straight line. A household is reached when the nearest
# station gets there within the target time. Click the map to add a station,
# click a station to remove it, or let "Best next" put one where it reaches the
# most people not yet reached. Health systems plan coverage this way (the
# 8-minute standard for the most urgent calls).
#
# Served by shiny::runApp (run.sh) on its own port; App reloads on save.
library(shiny)
library(leaflet)
# r/log.r: one log format across Cove's languages. box resolves ./ against
# the working directory, the project (run.sh cd's there).
box::use(./r/log)
log$log_info("__HOST__: Ambulance Reach starting on 127.0.0.1:{Sys.getenv('PORT')}")

# ── the city ─────────────────────────────────────────────────────────────────

CENTER <- c(lat = 39.7392, lng = -104.9903) # Denver's centre
KM_LAT <- 111.32
KM_LNG <- 111.32 * cos(CENTER[["lat"]] * pi / 180)
DETOUR <- 1.3 # street distance over the straight line, a usual urban figure

# Neighbourhoods: a centre, a spread (km) and how many households. Seeded, so
# every run of the app is the same city.
CITY <- local({
  set.seed(1859)
  hoods <- data.frame(
    dx = c(0, 4, -5, 7, -3, 9, -9, 2, 5, -7, 12, -12),
    dy = c(0, 5, 3, -4, -6, 8, -2, 10, -10, 9, -1, -9),
    sd = c(1.6, 1.4, 1.8, 1.2, 1.5, 1.0, 1.3, 1.1, 1.4, 0.9, 1.2, 1.0),
    n = c(1300, 700, 800, 500, 600, 300, 450, 350, 400, 200, 250, 150)
  )
  pts <- do.call(rbind, lapply(seq_len(nrow(hoods)), function(i) {
    h <- hoods[i, ]
    data.frame(x = rnorm(h$n, h$dx, h$sd), y = rnorm(h$n, h$dy, h$sd))
  }))
  pts$lat <- CENTER[["lat"]] + pts$y / KM_LAT
  pts$lng <- CENTER[["lng"]] + pts$x / KM_LNG
  pts
})

# Two stations to begin with, both downtown: a city that grew outward.
START <- data.frame(x = c(-0.5, 1.0), y = c(0.4, -0.8))

# Minutes from each household to its nearest station.
minutes_to_nearest <- function(stations, speed) {
  if (nrow(stations) == 0) return(rep(Inf, nrow(CITY)))
  d <- sapply(seq_len(nrow(stations)), function(i) sqrt((CITY$x - stations$x[i])^2 + (CITY$y - stations$y[i])^2))
  d <- if (is.matrix(d)) apply(d, 1, min) else min(d)
  d * DETOUR / speed * 60
}

# Where one more station reaches the most households not reached yet: tried
# at every household's own spot, the most a planner could hope to find.
best_next <- function(stations, speed, target) {
  now <- minutes_to_nearest(stations, speed) <= target
  todo <- CITY[!now, c("x", "y")]
  if (nrow(todo) == 0) return(NULL)
  reach_km <- target / 60 * speed / DETOUR
  cand <- todo[sample.int(nrow(todo), min(400, nrow(todo))), ]
  gain <- vapply(seq_len(nrow(cand)), function(i) sum((todo$x - cand$x[i])^2 + (todo$y - cand$y[i])^2 <= reach_km^2), numeric(1))
  cand[which.max(gain), ]
}

to_lat <- function(y) CENTER[["lat"]] + y / KM_LAT
to_lng <- function(x) CENTER[["lng"]] + x / KM_LNG

# ── the page ─────────────────────────────────────────────────────────────────

STAGE_CSS <- "
html, body { margin: 0; height: 100%; }
.container-fluid { padding: 0; }
#map { position: absolute; inset: 0; height: 100vh !important; }
.glass { background: rgba(255, 255, 255, 0.93); border: 1px solid rgba(0, 0, 0, 0.12);
  border-radius: 14px; box-shadow: 0 6px 24px rgba(0,0,0,.18); color: #1d2330; }
.stage-card { position: absolute; top: 16px; right: 16px; width: 340px; max-height: calc(100% - 32px);
  overflow: auto; padding: 12px 16px; z-index: 1000; }
.stage-card summary { font-size: 1.15rem; font-weight: 600; cursor: pointer; }
.stage-card[open] summary { margin-bottom: 8px; }
.big { font-size: 1.6rem; font-weight: 700; }
.buttons { display: flex; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
@media (max-width: 760px) {
  .stage-card { top: auto; bottom: 12px; left: 12px; right: 12px; width: auto; max-height: 45%; }
}
"

ui <- fluidPage(
  title = "__HOST__",
  tags$head(tags$style(HTML(STAGE_CSS))),
  leafletOutput("map"),
  tags$details(
    class = "stage-card glass", open = NA,
    tags$summary("Ambulance Reach"),
    tags$p("Click the map to add a station, click a station to remove it."),
    sliderInput("target", "Target response, minutes", 4, 15, 8, step = 1, width = "100%"),
    sliderInput("speed", "Ambulance speed, km/h", 20, 60, 35, step = 1, width = "100%"),
    tags$div(
      class = "buttons",
      actionButton("best", "Best next station", class = "btn btn-primary btn-sm"),
      actionButton("reset", "Start again", class = "btn btn-outline-secondary btn-sm")
    ),
    uiOutput("score")
  )
)

server <- function(input, output, session) {
  log$log_session(session)
  stations <- reactiveVal(START)

  output$map <- renderLeaflet({
    leaflet(options = leafletOptions(zoomControl = TRUE)) |>
      addTiles(attribution = "© OpenStreetMap contributors") |>
      setView(CENTER[["lng"]], CENTER[["lat"]], zoom = 11)
  })

  reach <- reactive(minutes_to_nearest(stations(), input$speed))

  # Redrawn into the same map, so it keeps its zoom and place.
  observe({
    st <- stations()
    m <- reach()
    ok <- m <= input$target
    leafletProxy("map") |>
      clearGroup("homes") |>
      clearGroup("stations") |>
      addCircles(lng = CITY$lng, lat = CITY$lat, radius = 40, stroke = FALSE, fillOpacity = 0.55,
                 fillColor = ifelse(ok, "#1a9850", "#d73027"), group = "homes") |>
      addCircles(lng = to_lng(st$x), lat = to_lat(st$y), radius = input$target / 60 * input$speed / DETOUR * 1000,
                 color = "#2c7bb6", weight = 1, fillOpacity = 0.06, group = "stations") |>
      addCircleMarkers(lng = to_lng(st$x), lat = to_lat(st$y), layerId = paste0("st", seq_len(nrow(st))), radius = 9,
                       color = "#ffffff", weight = 2, fillColor = "#2c7bb6", fillOpacity = 1, group = "stations",
                       label = paste("Station", seq_len(nrow(st))))
  })

  observeEvent(input$map_click, {
    p <- input$map_click
    st <- rbind(stations(), data.frame(x = (p$lng - CENTER[["lng"]]) * KM_LNG, y = (p$lat - CENTER[["lat"]]) * KM_LAT))
    stations(st)
    log$log_info("station added: {nrow(st)} stations")
  })
  observeEvent(input$map_marker_click, {
    id <- input$map_marker_click$id
    if (is.null(id) || !startsWith(id, "st")) return()
    i <- as.integer(sub("st", "", id))
    stations(stations()[-i, , drop = FALSE])
    log$log_info("station {i} removed")
  })
  observeEvent(input$best, {
    b <- best_next(stations(), input$speed, input$target)
    if (is.null(b)) return(showNotification("Every household is reached already."))
    stations(rbind(stations(), b))
    log$log_info("best next station at {round(b$x, 1)} km east, {round(b$y, 1)} km north")
  })
  observeEvent(input$reset, stations(START))

  output$score <- renderUI({
    m <- reach()
    covered <- mean(m <= input$target)
    p90 <- if (all(is.infinite(m))) "-" else sprintf("%.1f min", stats::quantile(m, 0.9))
    tagList(
      tags$div(class = "big", sprintf("%.1f%% reached", 100 * covered)),
      tags$p(sprintf("%s of %s households within %d minutes, from %d stations. Nine in ten are reached within %s.",
                     format(sum(m <= input$target), big.mark = ","), format(nrow(CITY), big.mark = ","),
                     input$target, nrow(stations()), p90))
    )
  })
}

shinyApp(ui, server)
