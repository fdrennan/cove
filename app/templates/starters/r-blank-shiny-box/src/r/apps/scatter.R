# One app: a scatter of random points, as many as the slider says. Every app
# in src/r/apps/ has the same shape - a title, a line saying what it does,
# and its own ui(id) and server(id) - and main.R gives it a card and a page.
box::use(
  shiny[NS, moduleServer, sliderInput, plotOutput, renderPlot],
  graphics[plot],
  stats[rnorm],
  r/log,
)

#' @export
title <- "Scatter"

#' @export
about <- "Random points, as many as you ask for."

#' @export
ui <- function(id) {
  log$log_fn()
  ns <- NS(id)
  list(
    sliderInput(ns("n"), "Points", min = 10, max = 500, value = 100),
    plotOutput(ns("plot"))
  )
}

#' @export
server <- function(id) {
  log$log_fn()
  moduleServer(id, function(input, output, session) {
    output$plot <- renderPlot({
      plot(rnorm(input$n), rnorm(input$n), pch = 19, col = "#3b82f6", xlab = "", ylab = "")
    })
  })
}
