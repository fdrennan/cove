# One app: notes kept for this visit - type one, add it, see the list.
box::use(
  shiny[NS, moduleServer, textInput, actionButton, uiOutput, renderUI, reactiveVal, observeEvent, updateTextInput, tags],
  r/log,
)

#' @export
title <- "Notes"

#' @export
about <- "Short notes, kept while the page is open."

#' @export
ui <- function(id) {
  log$log_fn()
  ns <- NS(id)
  list(
    textInput(ns("text"), "Note"),
    actionButton(ns("add"), "Add"),
    uiOutput(ns("list"))
  )
}

#' @export
server <- function(id) {
  log$log_fn()
  moduleServer(id, function(input, output, session) {
    notes <- reactiveVal(character())
    observeEvent(input$add, {
      if (nzchar(trimws(input$text))) {
        notes(c(input$text, notes()))
        updateTextInput(session, "text", value = "")
      }
    })
    output$list <- renderUI(tags$ul(lapply(notes(), tags$li)))
  })
}
