# The apps this site holds: every file in src/r/apps/ is one. Adding an app is
# adding a file there; nothing else names it.
box::use(r/log)

#' Every app, in file-name order: its id (the file's name), its title and what
#' it does (the module's `title` and `about`), and the module itself.
#' @export
apps <- function(dir = "src/r/apps") {
  log$log_fn()
  ids <- sort(sub("[.][rR]$", "", list.files(dir, "[.][rR]$")))
  lapply(ids, function(id) {
    here <- new.env()
    eval(bquote(box::use(app = src/r/apps/.(as.name(id)))), here)
    list(id = id, title = here$app$title, about = here$app$about, module = here$app)
  })
}
