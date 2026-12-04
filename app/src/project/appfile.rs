//! What kind of app a file starts, read from its name and its first lines -
//! the editor's bar says it ("Shiny app") and offers Run App for it
//! (operator, 2026-12-04: "in the .R app file we should know its a shiny
//! app (look at rstudio/posit logic for determining what kind of app is
//! supported, but keep it nice and clean").
//!
//! The rules follow what RStudio does, written here from its behaviour, not
//! its code (docs/ideas-and-licences.md):
//! - `app.R`, `ui.R`, `server.R` and `global.R` are a Shiny app's own files:
//!   Run App runs the folder (`shiny::runApp(dir)`). `app.R` counts only when
//!   it is Shiny's; the others are Shiny's by name.
//! - any other `.R` that builds an app with `shinyApp(` is a single-file app:
//!   Run App runs that file.
//! - an R Markdown or Quarto file with `runtime: shiny` (or `server: shiny`)
//!   is a Shiny document; Render runs it.
//! - Python: Shiny for Python, Streamlit and Dash, by what the file imports:
//!   the frameworks Posit's tools publish.
//!
//! A box module (`ui_module`/`server_module`, an ndexr platform page) is not
//! an app on its own and is never one here.

/// Enough of a file to find its imports and its app call.
const HEAD: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppFile {
    /// A Shiny app in R: its folder (app.R, ui.R, server.R, global.R) or this
    /// one file (`dir: false`).
    ShinyR { dir: bool },
    /// An R Markdown or Quarto document that runs on Shiny.
    ShinyDoc,
    ShinyPython,
    Streamlit,
    Dash,
}

impl AppFile {
    /// The words the editor's bar shows for it.
    pub fn label(self) -> &'static str {
        match self {
            AppFile::ShinyR { .. } => "Shiny app",
            AppFile::ShinyDoc => "Shiny document",
            AppFile::ShinyPython => "Shiny for Python app",
            AppFile::Streamlit => "Streamlit app",
            AppFile::Dash => "Dash app",
        }
    }

    /// How Run App starts it: R code for the R console, or a line for the
    /// Terminal. None: a document, which Render runs.
    pub fn run(self, path: &str) -> Option<Run> {
        let q = |p: &str| format!("'{}'", p.replace('\\', "\\\\").replace('\'', "\\'"));
        let sh = |p: &str| format!("'{}'", p.replace('\'', "'\\''"));
        let dir = path.rsplit_once('/').map_or(".", |(d, _)| if d.is_empty() { "/" } else { d });
        Some(match self {
            AppFile::ShinyR { dir: true } => Run::R(format!("shiny::runApp({}, launch.browser = FALSE)", q(dir))),
            AppFile::ShinyR { dir: false } => Run::R(format!("shiny::runApp({}, launch.browser = FALSE)", q(path))),
            AppFile::ShinyDoc => return None,
            AppFile::ShinyPython => Run::Terminal(format!("cd {} && shiny run --reload {}", sh(dir), sh(path.rsplit('/').next().unwrap_or(path)))),
            AppFile::Streamlit => Run::Terminal(format!("cd {} && streamlit run {} --server.headless true", sh(dir), sh(path.rsplit('/').next().unwrap_or(path)))),
            AppFile::Dash => Run::Terminal(format!("cd {} && python {}", sh(dir), sh(path.rsplit('/').next().unwrap_or(path)))),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    R(String),
    Terminal(String),
}

/// The app `path` starts, given its text; None when it starts none.
pub fn of(path: &str, text: &str) -> Option<AppFile> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let mut cut = text.len().min(HEAD);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &text[..cut];
    let has = |w: &str| head.contains(w);
    let shiny_r = has("shinyApp(") || has("library(shiny)") || has("require(shiny)") || has("shiny::") || has("box::use(shiny");
    if has("ui_module") && has("server_module") {
        return None;
    }
    if lower.ends_with(".r") {
        return match name {
            "ui.R" | "server.R" | "global.R" => Some(AppFile::ShinyR { dir: true }),
            "app.R" if shiny_r => Some(AppFile::ShinyR { dir: true }),
            _ if has("shinyApp(") => Some(AppFile::ShinyR { dir: false }),
            _ => None,
        };
    }
    if lower.ends_with(".rmd") || lower.ends_with(".qmd") {
        let front = head.strip_prefix("---").and_then(|r| r.split("\n---").next()).unwrap_or("");
        let shiny = front.lines().any(|l| {
            let l = l.trim().replace(['"', '\''], "");
            l == "runtime: shiny" || l == "runtime: shiny_prerendered" || l == "server: shiny"
        });
        return shiny.then_some(AppFile::ShinyDoc);
    }
    if lower.ends_with(".py") {
        let imports = |m: &str| head.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with(&format!("import {m}")) || l.starts_with(&format!("from {m} import")) || l.starts_with(&format!("from {m}."))
        });
        if imports("shiny") {
            return Some(AppFile::ShinyPython);
        }
        if imports("streamlit") {
            return Some(AppFile::Streamlit);
        }
        if imports("dash") && (has("Dash(") || has("dash.Dash")) {
            return Some(AppFile::Dash);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shiny_files_are_known_by_name_and_by_their_app_call() {
        assert_eq!(of("/p/app.R", "library(shiny)\nui <- fluidPage()\nshinyApp(ui, server)"), Some(AppFile::ShinyR { dir: true }));
        assert_eq!(of("/p/server.R", "function(input, output) {}"), Some(AppFile::ShinyR { dir: true }));
        assert_eq!(of("/p/ui.R", "fluidPage()"), Some(AppFile::ShinyR { dir: true }));
        assert_eq!(of("/p/explore.R", "ui <- fluidPage()\nshinyApp(ui, function(input, output) {})"), Some(AppFile::ShinyR { dir: false }));
        // An app.R that is not Shiny's (a plumber API, a script) is not one.
        assert_eq!(of("/p/app.R", "pr <- plumber::pr()\npr_run(pr)"), None);
        assert_eq!(of("/p/analysis.R", "x <- 1:10\nplot(x)"), None);
        // An ndexr platform page is a module, not an app to run alone.
        assert_eq!(of("/p/module.R", "ui_module <- function(id) {}\nserver_module <- function(id) {}\nshinyApp"), None);
    }

    #[test]
    fn documents_and_python_frameworks() {
        assert_eq!(of("/p/report.Rmd", "---\ntitle: x\nruntime: shiny\n---\n\nhi"), Some(AppFile::ShinyDoc));
        assert_eq!(of("/p/report.qmd", "---\nserver: shiny\n---\n"), Some(AppFile::ShinyDoc));
        assert_eq!(of("/p/report.qmd", "---\ntitle: x\n---\nruntime: shiny"), None);
        assert_eq!(of("/p/app.py", "from shiny import App, ui\napp = App(ui.page_fluid(), None)"), Some(AppFile::ShinyPython));
        assert_eq!(of("/p/app.py", "from shiny.express import input\n"), Some(AppFile::ShinyPython));
        assert_eq!(of("/p/main.py", "import streamlit as st\nst.write(1)"), Some(AppFile::Streamlit));
        assert_eq!(of("/p/app.py", "from dash import Dash, html\napp = Dash(__name__)"), Some(AppFile::Dash));
        assert_eq!(of("/p/tool.py", "import json\n"), None);
    }

    #[test]
    fn run_app_runs_the_folder_or_the_file() {
        assert_eq!(AppFile::ShinyR { dir: true }.run("/home/a/p/app.R"), Some(Run::R("shiny::runApp('/home/a/p', launch.browser = FALSE)".into())));
        assert_eq!(AppFile::ShinyR { dir: false }.run("/home/a/p/it's.R"), Some(Run::R("shiny::runApp('/home/a/p/it\\'s.R', launch.browser = FALSE)".into())));
        assert_eq!(AppFile::ShinyPython.run("/home/a/p/app.py"), Some(Run::Terminal("cd '/home/a/p' && shiny run --reload 'app.py'".into())));
        assert_eq!(AppFile::ShinyDoc.run("/p/r.Rmd"), None);
    }
}
