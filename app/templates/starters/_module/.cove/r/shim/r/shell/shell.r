# The platform's page shell, as a Cove without the platform serves a module
# (.cove/r/serve.R): Bootstrap 5, as the platform's pages are, the title from
# head_args, and the module's body. The platform's navbar, footer and theme
# are not here; a module's own styles are.

#' @export
ui_shell <- function(ns, request, head_args = list(), body = NULL, ...) {
  bslib::page_fluid(theme = bslib::bs_theme(version = 5), title = head_args$title, body)
}

#' @export
server_shell <- function(id, parent_session = NULL, inner = NULL, ...) {
  if (is.function(inner)) shiny::moduleServer(id, inner)
}
