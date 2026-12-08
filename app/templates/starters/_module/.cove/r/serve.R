# module.r served as an app of its own (.cove/r/run.sh), on a Cove without
# ndexr's platform. A module asks the platform for three things - its page
# (shell$ui_shell), its server (shell$server_shell) and timing
# (timing$measured) - and .cove/r/shim answers each the plain Shiny way, so
# the same module.r runs on the platform and here unchanged.
#
# box resolves ./ against this script's folder; set to the project (run.sh
# cd's there), ./module is module.r. The shim is on box.path, where the
# module's `box::use(r / shell / shell)` looks.
options(box.path = normalizePath(".cove/r/shim"))
box::set_script_path(file.path(getwd(), "serve.R"))
box::use(./r/log)
box::use(site = ./module)
log$log_info("{basename(getwd())}: Shiny module starting on 127.0.0.1:{Sys.getenv('PORT')}")

ui <- function(request) site$ui_module("app", request)
server <- function(input, output, session) {
  log$log_session(session)
  site$server_module("app", session)
}

shiny::runApp(shiny::shinyApp(ui, server), host = "127.0.0.1", port = as.integer(Sys.getenv("PORT")), launch.browser = FALSE)
