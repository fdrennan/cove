# The site: a home page with a card for every app, and each app on a page of
# its own. The apps come from src/r/packages/registry.R, which finds them in
# src/r/apps/, so this file never names one.
box::use(
  shiny[NS, moduleServer, bootstrapPage, tags, div, h1, h3, p, actionLink, actionButton, tabsetPanel, tabPanelBody, updateTabsetPanel, observeEvent],
  src/r/packages/registry,
  r/log,
)

#' @export
ui <- function(id) {
  log$log_fn()
  ns <- NS(id)
  apps <- registry$apps()
  card <- function(a) {
    div(class = "app-card", `data-cove-source` = a$file,
      h3(a$title),
      p(a$about),
      actionButton(ns(paste0("open_", a$id)), "Open", class = "btn-primary")
    )
  }
  pages <- c(
    # data-cove-source names the file behind each page, so Cove's Files and
    # Editor follow what is open (src/js/cove-source.js).
    list(tabPanelBody("home", div(`data-cove-source` = "src/r/main.R", `data-cove-page` = "",
      h1("__HOST__"),
      p(class = "lead", sprintf("%d app%s", length(apps), if (length(apps) == 1) "" else "s")),
      div(class = "app-cards", lapply(apps, card))
    ))),
    lapply(apps, function(a) tabPanelBody(a$id, div(`data-cove-source` = a$file, `data-cove-page` = "", h1(a$title), a$module$ui(ns(a$id)))))
  )
  # bootstrapPage brings Bootstrap, which hides every page but the one shown.
  bootstrapPage(
    tags$head(
      tags$link(rel = "stylesheet", href = "app-css/style.css"),
      tags$script(src = "app-js/app.js"),
      tags$script(src = "app-js/cove-source.js")
    ),
    tags$nav(class = "shell-nav",
      actionLink(ns("home"), "All apps", class = "brand"),
      lapply(apps, function(a) actionLink(ns(paste0("go_", a$id)), a$title))
    ),
    tags$main(do.call(tabsetPanel, c(list(id = ns("page"), type = "hidden"), pages)))
  )
}

#' @export
server <- function(id) {
  log$log_fn()
  moduleServer(id, function(input, output, session) {
    show <- function(page) updateTabsetPanel(session, "page", selected = page)
    observeEvent(input$home, show("home"))
    for (a in registry$apps()) {
      local({
        app <- a
        app$module$server(app$id)
        observeEvent(input[[paste0("open_", app$id)]], show(app$id))
        observeEvent(input[[paste0("go_", app$id)]], show(app$id))
      })
    }
  })
}
