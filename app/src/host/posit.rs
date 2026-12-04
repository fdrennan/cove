//! Publish to Posit Connect Cloud, the way RStudio and Workbench do it
//! (operator, 2026-12-04: "push button deployment to posit cloud for all posit
//! supported frameworks, should be easy like in rstudio with push button
//! publish though let user know its external, should more or less be the same
//! exact experience that workbench provides").
//!
//! Cove does none of the publishing itself: it runs Posit's own tools from the
//! stack (rsconnect 1.10.0 for R, rsconnect-python 1.32.0, both in
//! env/r4.6_py3.13-release on 2026-12-04), in the project's own environment
//! (`.cove/<language>/env.sh`, the one Build and Start use), as the person.
//! What a publish leaves behind is theirs too: rsconnect writes
//! `rsconnect/connect.posit.cloud/<account>/<name>.dcf` and rsconnect-python
//! `rsconnect-python/<folder>.json` in the project, and a second Publish goes
//! to the same content, as in RStudio. `before` reads those records back.
//!
//! The credentials are a Connect Cloud client ID and secret
//! (login.posit.cloud/identity/credentials) and the account's name
//! (connect.posit.cloud/whoami): one pair both tools take, and the only sign-in
//! that works on a server with no browser of its own. host/secrets.rs keeps
//! them (kind "posit"); a publish hands them to the tools through a 0600 file
//! it removes when the job ends, never on a command line or in a job's log. testapp.ndexr.io's deploy.sh published the
//! same way first.

use std::path::{Path, PathBuf};

use crate::api::{shell_quote, JobView, PositDeployment, PositView};

/// Posit's server name, as both tools take it.
const SERVER: &str = "connect.posit.cloud";

/// Never sent: Cove's own, the tools' own records, secrets and caches.
const SKIP_DIRS: [&str; 9] = ["supporting_docs", "rsconnect", "rsconnect-python", "node_modules", "__pycache__", "target", "renv", "venv", "env"];

/// Sent only when ticked: the notes and the platform's files that describe the
/// project to Cove's agents and ndexr's servers, not to Posit.
const UNTICKED: [&str; 6] = ["CLAUDE.md", "CONTEXT.md", "AGENTS.md", "nginx.conf", "deploy.sh", "requirements.txt.lock"];

/// More than this many files is not an app to send whole.
const MOST: usize = 2000;

/// The kept account's name, "" when there is none. The credentials
/// themselves are kept as Claude's and OpenAI's are (host/secrets.rs, kind
/// "posit"; Credentials and connections shows them): in the person's AWS Secrets
/// Manager when they are signed in to AWS, else 0600 in their home.
pub fn account() -> String {
    crate::host::secrets::posit_account()
}

/// The project's top-level file names.
fn top(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// The start of a file, enough to find an import.
fn head(p: &Path) -> String {
    use std::io::Read;
    let mut s = String::new();
    if let Ok(f) = std::fs::File::open(p) {
        let _ = f.take(64 * 1024).read_to_string(&mut s);
    }
    s
}

/// What the project is to Posit: (kind, words, the file it opens on), or why
/// it cannot go. Read off its top-level files, like apps.rs `framework`. The
/// kinds are the ones Connect Cloud lists (R: Shiny, Quarto, R Markdown;
/// Python: Shiny, Streamlit, Dash, Quarto, Jupyter; static files) that
/// Posit's tools publish to it.
pub fn kind(dir: &Path) -> Result<(&'static str, &'static str, String), String> {
    let files = top(dir);
    let has = |n: &str| files.iter().any(|f| f == n);
    let ext = |e: &str| files.iter().find(|f| f.rsplit_once('.').is_some_and(|(_, x)| x == e)).cloned();
    if has("app.R") || (has("ui.R") && has("server.R")) {
        return Ok(("shiny", "R · Shiny", String::new()));
    }
    if has("module.r") {
        return Err("This is a Shiny module, a page of ndexr's platform. Connect Cloud runs a whole Shiny app (app.R): ask the agent to make it one first.".into());
    }
    let py: Vec<String> = files.iter().filter(|f| f.ends_with(".py")).take(8).map(|f| head(&dir.join(f))).collect();
    let imports = |words: &[&str]| py.iter().any(|t| words.iter().any(|w| t.contains(w)));
    if imports(&["from shiny", "import shiny"]) {
        return Ok(("shiny-python", "Python · Shiny", String::new()));
    }
    if imports(&["import streamlit"]) {
        return Ok(("streamlit", "Python · Streamlit", String::new()));
    }
    if imports(&["import dash", "from dash"]) {
        return Ok(("dash", "Python · Dash", String::new()));
    }
    if has("_quarto.yml") || ext("qmd").is_some() {
        return Ok(("quarto", "Quarto", ext("qmd").unwrap_or_default()));
    }
    if let Some(nb) = ext("ipynb") {
        return Ok(("notebook", "Jupyter notebook", nb));
    }
    if let Some(rmd) = ext("Rmd") {
        return Ok(("rmarkdown", "R Markdown", rmd));
    }
    if imports(&["fastapi", "flask"]) {
        return Err("Posit lists FastAPI and Flask for Posit Connect and shinyapps.io; Connect Cloud takes Shiny, Streamlit, Dash, Quarto, Jupyter and static pages.".into());
    }
    if has("index.html") {
        return Ok(("html", "Static pages", "index.html".into()));
    }
    Err("Connect Cloud takes Shiny (R or Python), Streamlit, Dash, Quarto, R Markdown, Jupyter notebooks and static pages. This project is none of those yet.".into())
}

/// Every file a publish could send, relative, and whether it is ticked.
/// Hidden files and folders (.cove, .git, .Renviron, .env) never are.
fn files(dir: &Path) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = e.path();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(p);
                }
            } else if t.is_file() {
                let rel = p.strip_prefix(dir).map(|r| r.display().to_string()).unwrap_or(name.clone());
                let ticked = !UNTICKED.contains(&rel.as_str());
                out.push((rel, ticked));
                if out.len() >= MOST {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// Earlier publishes to Connect Cloud, from the tools' own records.
fn before(dir: &Path) -> Vec<PositDeployment> {
    let mut out = Vec::new();
    // rsconnect (R): rsconnect/<server>/<account>/<name>.dcf, "key: value".
    let mut stack = vec![dir.join("rsconnect").join(SERVER)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "dcf") {
                let t = std::fs::read_to_string(&p).unwrap_or_default();
                let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}:")).map(|v| v.trim().to_owned())).unwrap_or_default();
                let title = Some(get("title")).filter(|s| !s.is_empty()).unwrap_or_else(|| get("name"));
                out.push(PositDeployment { title, url: get("url"), account: get("account") });
            }
        }
    }
    // rsconnect-python: rsconnect-python/<folder>.json, keyed by server.
    for e in std::fs::read_dir(dir.join("rsconnect-python")).into_iter().flatten().flatten() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(e.path()).unwrap_or_default()) else { continue };
        for (server, d) in v.as_object().into_iter().flatten() {
            if !server.contains("posit.cloud") {
                continue;
            }
            let s = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
            let url = Some(s("app_url")).filter(|u| !u.is_empty()).unwrap_or_else(|| s("dashboard_url"));
            out.push(PositDeployment { title: s("title"), url, account: s("account_name") });
        }
    }
    out
}

pub fn status(dir: &Path) -> PositView {
    let (kind, label, why_not) = match kind(dir) {
        Ok((k, l, _)) => (k.to_owned(), l.to_owned(), String::new()),
        Err(e) => (String::new(), String::new(), e),
    };
    PositView { kind, label, why_not, account: account(), files: files(dir), before: before(dir) }
}

fn slot(host: &str) -> &'static str {
    static KINDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, &'static str>>> = std::sync::OnceLock::new();
    let mut m = KINDS.get_or_init(Default::default).lock().unwrap();
    m.entry(host.to_owned()).or_insert_with(|| Box::leak(format!("posit {host}").into_boxed_str()))
}

pub fn job(host: &str) -> JobView {
    crate::host::stack::jobs::view(slot(host))
}

/// The project's environment, as its Build and Start enter it: its own
/// `.cove/<language>/env.sh`, else the stack's R and Python set through
/// `.cove/stack.sh`. Both tools are in that set.
fn enter(dir: &Path, language: &str) -> Result<String, String> {
    let own = format!(".cove/{language}/env.sh");
    if !language.is_empty() && dir.join(&own).is_file() {
        return Ok(format!(". ./{own}"));
    }
    if dir.join(".cove/stack.sh").is_file() {
        return Ok(". ./.cove/stack.sh && stack_here && stack_enter && stack_ml env/r4.6_py3.13-release".into());
    }
    Err("this project has no .cove/stack.sh to reach the ndexr stack, where Posit's publishing tools are".into())
}

/// requirements.txt from what the project's Python imports, pinned to what the
/// environment has, when the project has none: rsconnect-python's own fallback
/// is `pip freeze` of the whole environment, every package in the stack's set.
const REQUIREMENTS: &str = r#"if [ ! -f requirements.txt ]; then python3 - <<'PY' || exit 1
import ast, json, pathlib, importlib.metadata as m
names = set()
def scan(src):
    try:
        tree = ast.parse(src)
    except SyntaxError:
        return
    for n in ast.walk(tree):
        if isinstance(n, ast.Import):
            names.update(a.name.split('.')[0] for a in n.names)
        elif isinstance(n, ast.ImportFrom) and n.module and n.level == 0:
            names.add(n.module.split('.')[0])
for p in pathlib.Path('.').rglob('*.py'):
    if not any(part.startswith('.') for part in p.parts):
        scan(p.read_text(errors='ignore'))
for p in pathlib.Path('.').glob('*.ipynb'):
    for c in json.loads(p.read_text()).get('cells', []):
        if c.get('cell_type') == 'code':
            scan(''.join(l for l in c.get('source', []) if not l.lstrip().startswith(('%', '!'))))
dists = m.packages_distributions()
pins = set()
for n in names:
    for d in dists.get(n, []):
        try:
            pins.add(f"{d}=={m.version(d)}")
        except m.PackageNotFoundError:
            pins.add(d)
pathlib.Path('requirements.txt').write_text(''.join(p + '\n' for p in sorted(pins)))
print('requirements.txt written from the imports, for Posit to install:', ', '.join(sorted(pins)) or 'none')
PY
fi"#;

/// R's side: rsconnect's deployApp, as RStudio's Publish calls it. ndexr's
/// own package repository goes out of `repos` first: its binaries are built
/// for ndexr's stack, and Posit installs each package from where the
/// manifest says (measured 2026-12-04 on testapp.ndexr.io: with it, 26 of 31
/// packages named repo.ndexr.io; without it, all 31 named CRAN).
const R_DEPLOY: &str = r#"Rscript - <<'R'
r <- getOption("repos")
options(repos = r[names(r) != "ndexr"])
if (!requireNamespace("rsconnect", quietly = TRUE)) stop("rsconnect is not in this R: it comes with the stack's R set (env/r4.6_py3.13-release)")
account <- Sys.getenv("CONNECT_CLOUD_ACCOUNT")
invisible(rsconnect::connectCloudClientCredentials(
  clientId = Sys.getenv("CONNECT_CLOUD_CLIENT_ID"),
  clientSecret = Sys.getenv("CONNECT_CLOUD_CLIENT_SECRET"),
  accountName = account, quiet = TRUE))
doc <- Sys.getenv("COVE_POSIT_DOC")
ok <- rsconnect::deployApp(
  appDir = ".",
  appFiles = readLines(Sys.getenv("COVE_POSIT_FILES")),
  appPrimaryDoc = if (nzchar(doc)) doc,
  appTitle = Sys.getenv("COVE_POSIT_TITLE"),
  account = account,
  server = "connect.posit.cloud",
  launch.browser = FALSE,
  forceUpdate = TRUE)
if (identical(ok, FALSE)) quit(status = 1)
R"#;

/// Publish `files` of the project under `title`, as a job.
pub fn publish(host: &str, dir: &Path, title: &str, chosen: &[String]) -> Result<JobView, String> {
    let Some(vars) = crate::host::secrets::posit_env() else {
        return Err("connect your Posit Connect Cloud account first".into());
    };
    let (kind, _, doc) = kind(dir)?;
    let title = title.trim();
    if title.is_empty() || title.contains('\n') {
        return Err("give it a title".into());
    }
    let all = files(dir);
    for f in chosen {
        if !all.iter().any(|(p, _)| p == f) {
            return Err(format!("{f} is not one of the project's files"));
        }
    }
    if chosen.is_empty() {
        return Err("tick at least one file".into());
    }
    let r_side = matches!(kind, "shiny" | "rmarkdown") || (kind == "quarto" && crate::host::apps::language(dir).0 == "r");
    let language = if r_side { "r" } else { "python" };
    let env = enter(dir, language)?;
    let quarto = if kind == "quarto" { "\n{ ml Quarto >/dev/null 2>&1 || true; }" } else { "" };
    // The credentials for this job alone: 0600 before they are in it, and
    // removed when the job ends, whichever way.
    let cache = PathBuf::from(crate::host::home()).join(".cache/cove");
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let env_file = cache.join(format!("posit-{host}.env"));
    std::fs::write(&env_file, b"").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&env_file, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    std::fs::write(&env_file, vars.iter().map(|(k, v)| format!("{k}={}\n", shell_quote(v))).collect::<String>()).map_err(|e| e.to_string())?;
    let creds = shell_quote(&env_file.display().to_string());
    let tool = if r_side {
        let list = cache.join(format!("posit-{host}.files"));
        std::fs::write(&list, chosen.join("\n") + "\n").map_err(|e| e.to_string())?;
        format!(
            "COVE_POSIT_FILES={} COVE_POSIT_TITLE={} COVE_POSIT_DOC={} {R_DEPLOY}",
            shell_quote(&list.display().to_string()),
            shell_quote(title),
            shell_quote(&doc)
        )
    } else {
        // rsconnect-python sends the folder less what it is told to leave:
        // every hidden or skipped entry at the top, and each unticked file.
        let mut leave: Vec<String> = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
                leave.push(if e.path().is_dir() { format!("{name}/**") } else { name });
            }
        }
        leave.extend(all.iter().filter(|(p, _)| !chosen.contains(p)).map(|(p, _)| p.clone()));
        let excludes: String = leave.iter().map(|x| format!(" -x {}", shell_quote(x))).collect();
        let sub = match kind {
            "shiny-python" => "shiny",
            "notebook" => "notebook",
            k => k,
        };
        let target = if matches!(kind, "notebook" | "quarto") && !doc.is_empty() { shell_quote(&doc) } else { ".".to_owned() };
        let needs = if matches!(kind, "html" | "quarto") { String::new() } else { format!("{REQUIREMENTS}\n") };
        format!("{needs}rsconnect deploy {sub} {target} --connect-cloud -A \"$CONNECT_CLOUD_ACCOUNT\" -t {}{excludes}", shell_quote(title))
    };
    // One step a line, each ending the job when it fails: a chain of && with
    // a heredoc in it would run the deploy after a failed environment.
    let cmd = format!(
        "trap \"rm -f {creds}\" EXIT\ncd {} || exit 1\nset -a; . {creds} || exit 1; set +a\nrm -f {creds}\necho \"Publishing to Posit Connect Cloud, outside ndexr, as $CONNECT_CLOUD_ACCOUNT\"\n{env} || exit 1{quarto}\n{tool}",
        shell_quote(&dir.display().to_string())
    );
    crate::host::stack::jobs::start(slot(host), format!("publish {host} to Posit Connect Cloud"), cmd, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real publish of the project at COVE_POSIT_DIR (its own files, ticked
    /// as the window ticks them) with the kept credentials: it puts content on
    /// Posit, so it runs only when asked:
    /// `COVE_POSIT_DIR=<project> cargo test --bin cove posit_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn posit_live() {
        let dir = PathBuf::from(std::env::var("COVE_POSIT_DIR").expect("COVE_POSIT_DIR"));
        let host = dir.file_name().unwrap().to_string_lossy().into_owned();
        let v = status(&dir);
        assert!(!v.kind.is_empty(), "{}", v.why_not);
        let chosen: Vec<String> = v.files.iter().filter(|(_, t)| *t).map(|(p, _)| p.clone()).collect();
        println!("{} · {} · {:?}", v.label, v.account, chosen);
        publish(&host, &dir, host.split('.').next().unwrap(), &chosen).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(900);
        let j = loop {
            let j = job(&host);
            if !j.running || std::time::Instant::now() > end {
                break j;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        };
        for l in &j.lines {
            println!("{l}");
        }
        assert_eq!(j.ok, Some(true));
        assert!(!status(&dir).before.is_empty(), "rsconnect left no record");
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cove-posit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_kind_is_read_off_the_files() {
        let d = temp("kind");
        std::fs::write(d.join("module.r"), "ui_module <- function(id, request) {}\n").unwrap();
        assert!(kind(&d).is_err());
        std::fs::write(d.join("app.R"), "library(shiny)\n").unwrap();
        assert_eq!(kind(&d).unwrap().0, "shiny");
        std::fs::remove_file(d.join("app.R")).unwrap();
        std::fs::remove_file(d.join("module.r")).unwrap();
        std::fs::write(d.join("app.py"), "import streamlit as st\n").unwrap();
        assert_eq!(kind(&d).unwrap().0, "streamlit");
        std::fs::write(d.join("app.py"), "from shiny import App\n").unwrap();
        assert_eq!(kind(&d).unwrap().0, "shiny-python");
        std::fs::write(d.join("app.py"), "from dash import Dash\n").unwrap();
        assert_eq!(kind(&d).unwrap().0, "dash");
        std::fs::write(d.join("app.py"), "from fastapi import FastAPI\n").unwrap();
        assert!(kind(&d).is_err());
        std::fs::write(d.join("report.qmd"), "---\ntitle: x\n---\n").unwrap();
        assert_eq!(kind(&d).unwrap(), ("quarto", "Quarto", "report.qmd".to_owned()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hidden_and_cove_files_are_never_sent() {
        let d = temp("files");
        for f in [".Renviron", ".cove/app.env", ".git/HEAD", "supporting_docs/big.mp4", "rsconnect/x.dcf", "app.R", "r/log.r", "CLAUDE.md"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let f = files(&d);
        assert_eq!(f, [("CLAUDE.md".to_owned(), false), ("app.R".to_owned(), true), ("r/log.r".to_owned(), true)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn earlier_publishes_are_read_from_the_tools_records() {
        let d = temp("before");
        let r = d.join("rsconnect/connect.posit.cloud/me");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("testapp.dcf"), "name: testapp\ntitle: Test app\naccount: me\nurl: https://abc.share.connect.posit.cloud/\n").unwrap();
        std::fs::create_dir_all(d.join("rsconnect-python")).unwrap();
        std::fs::write(d.join("rsconnect-python/x.json"), r#"{"https://api.connect.posit.cloud": {"title": "Py", "app_url": "https://def.share.connect.posit.cloud/"}}"#).unwrap();
        let mut b = before(&d);
        b.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].title.as_str(), b[0].url.as_str()), ("Py", "https://def.share.connect.posit.cloud/"));
        assert_eq!((b[1].title.as_str(), b[1].account.as_str()), ("Test app", "me"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
