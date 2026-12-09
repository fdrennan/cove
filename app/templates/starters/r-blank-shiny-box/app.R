# __HOST__ - one Shiny app that holds many: each app is a box module in
# src/r/apps/, the code they share is in src/r/packages/, styles in src/css/
# and browser code in src/js/. Imported with box::use - never library().
# shiny::runApp(".") serves this file (run.sh).
options(box.path = getwd())
# box keeps every module it has loaded; Shiny's reload on a save re-runs this
# file, so the cache goes first or an edit under src/r/ never reaches the page.
box::purge_cache()
box::use(src/r/main, r/log)

# /css/ and /js/ belong to the server in front of every site, so the app's
# own files are served under names of their own.
shiny::addResourcePath("app-css", "src/css")
shiny::addResourcePath("app-js", "src/js")

log$log_info("__HOST__: Shiny app starting on 127.0.0.1:{Sys.getenv('PORT')}")
shiny::shinyApp(main$ui("main"), function(input, output, session) {
  log$log_session(session)
  main$server("main")
})
