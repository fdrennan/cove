# __HOST__

Chaos Lab: the Lorenz system solved in base R, two runs a hair apart parting
ways, steered with sliders. A Shiny app on its own server: `app.R` holds
`ui`, `server` and `shinyApp(ui, server)`, served by `shiny::runApp` on the
port in `.cove/app.env`, with R and shiny from the ndexr stack.

## Files
- app.R - the whole app: lorenz() and rk4(), ui_chaos/server_chaos, the page
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

Logging: r/log.r (log$log_info, log_fn in every ui_/server_), one format across languages; LOG_LEVEL=DEBUG for more.
