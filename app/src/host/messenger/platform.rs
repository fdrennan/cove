//! The platform's own R, for the two request actions that must stay one story
//! with the rest of ndexr: filing a request (complaints.r file_complaint: the
//! row, the operator's text message, a turn in the site's thread) and an
//! admin's answer or status change (update_complaint: the reply, the thread
//! message, the site's thread rewritten). The same calls Cove makes
//! (cove.ndexr.io app/src/host.rs REQUEST_R, host/messages.rs UPDATE_R), run
//! the way Cove runs them: the checkout's .env, the stack's R environment.
//!
//! Everything else about requests is plain SQL in db.rs.

use std::process::Command;

use serde_json::Value;

/// The checkout whose src/r this runs. MESSENGER_PLATFORM_ROOT overrides.
fn root() -> String {
    std::env::var("MESSENGER_PLATFORM_ROOT").unwrap_or_else(|_| crate::host::platform_root().display().to_string())
}

/// The R environment every platform script runs in (Cove's PLATFORM_ENV).
const ENV: &str = "env/r4.6_py3.13-release";
/// Where site threads live (Cove's HOST_RUNS).
const HOST_RUNS: &str = "/srv/ndexr/host_runs";
/// Seconds an R call may take before it is given up on.
const LIMIT: u32 = 90;

/// The preamble both scripts share: arguments, a JSON answer, box, and the
/// thread directory pointed at the host's.
const HEAD: &str = r#"
args <- commandArgs(TRUE)
out <- function(x) { cat("\n@@", jsonlite::toJSON(x, auto_unbox = TRUE, null = "null"), "\n", sep = ""); quit(status = 0) }
text <- function(f) paste(readLines(f, warn = FALSE, encoding = "UTF-8"), collapse = "\n")
options(box.path = Sys.getenv("NDEXR_SRC"))
box::use(host = r/host, cp = r/complaints/complaints)
e <- environment(host$host_run_claude)
unlockBinding("HOST_RUNS_DIR", e); assign("HOST_RUNS_DIR", Sys.getenv("NDEXR_HOST_RUNS"), envir = e); lockBinding("HOST_RUNS_DIR", e)
"#;

/// args: email, domain, urgency, file(what), file(trying)
const FILE_R: &str = r#"
r <- tryCatch(cp$file_complaint(args[[1]], args[[2]], page_url = "https://messenger.ndexr.io/",
                                what_sucks = text(args[[4]]), trying_to = text(args[[5]]), urgency = args[[3]]),
              error = function(e) out(list(error = conditionMessage(e))))
out(list(id = r$id, sms_ok = isTRUE(r$sms_ok)))
"#;

/// args: id, status ("" for none), by, file(reply)
const UPDATE_R: &str = r#"
status <- args[[2]]; reply <- text(args[[4]])
r <- tryCatch({
  cp$update_complaint(as.integer(args[[1]]), status = if (nzchar(status)) status else NULL,
                      reply = if (nzchar(reply)) reply else NULL, by = args[[3]])
  list(ok = TRUE)
}, error = function(e) list(error = conditionMessage(e)))
out(r)
"#;

/// The line after the last "@@" marker: R's packages print on stdout too.
fn answer(stdout: &str) -> Option<Value> {
    serde_json::from_str(stdout.rsplit("\n@@").next()?.lines().next()?.trim()).ok()
}

/// Run `body` (after HEAD) with `args`; each of `texts` rides in a file of
/// its own, after `args`, never on a command line. One JSON answer; `{"error": …}` is Err.
fn run(name: &str, body: &str, args: &[&str], texts: &[&str]) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!("messenger-{}-{name}-{}", std::process::id(), seq()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let script = dir.join("run.R");
    std::fs::write(&script, format!("{HEAD}{body}")).map_err(|e| e.to_string())?;
    let mut argv: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    for (i, t) in texts.iter().enumerate() {
        let f = dir.join(format!("text-{i}.txt"));
        std::fs::write(&f, t).map_err(|e| e.to_string())?;
        argv.push(f.display().to_string());
    }
    let cmd = format!(
        "cd \"$ROOT\" || exit 1; set -a; [ -r .env ] && . ./.env; set +a; \
         case \"$POSTGRES_HOST\" in postgres | pgbouncer) export POSTGRES_HOST=127.0.0.1 ;; esac; \
         [ \"$POSTGRES_DIRECT_HOST\" = postgres ] && export POSTGRES_DIRECT_HOST=127.0.0.1; \
         export NDEXR_HOST_LOCAL=1 NDEXR_SRC=\"$ROOT/src\" NDEXR_HOST_RUNS={HOST_RUNS} LANG=C.UTF-8; \
         set +u; . /opt/ndexr/stack/use.sh >/dev/null 2>&1; ml {ENV} >/dev/null 2>&1; \
         exec timeout {LIMIT} Rscript --no-save --no-restore-data \"$@\""
    );
    let out = Command::new("bash").arg("-c").arg(&cmd).arg("bash").arg(&script).args(&argv).env("ROOT", root()).output();
    let _ = std::fs::remove_dir_all(&dir);
    let out = out.map_err(|e| format!("could not start R: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v = answer(&stdout).ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        let last: Vec<&str> = err.lines().filter(|l| !l.starts_with("<pool>") && !l.trim().is_empty()).collect();
        eprintln!("platform R {name} gave no answer: {}", last.join(" | "));
        format!("the platform did not answer ({})", last.last().copied().unwrap_or("no output"))
    })?;
    match v["error"].as_str() {
        Some(e) => Err(e.to_owned()),
        None => Ok(v),
    }
}

fn seq() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// file_complaint as `email`; the new request's id.
pub fn file(email: &str, domain: &str, what: &str, trying: &str, blocked: bool) -> Result<i64, String> {
    let v = run("file", FILE_R, &[email, domain, if blocked { "blocked" } else { "normal" }], &[what, trying])?;
    if !v["sms_ok"].as_bool().unwrap_or(false) {
        eprintln!("request {} filed, but the operator's text was not sent (the loop retries)", v["id"]);
    }
    v["id"].as_i64().ok_or_else(|| "the request was not stored".into())
}

/// update_complaint as an admin: `status` "" for none, `reply` "" for none.
pub fn update(id: i64, status: &str, reply: &str, by: &str) -> Result<(), String> {
    run("update", UPDATE_R, &[&id.to_string(), status, by], &[reply]).map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_answer_after_package_noise() {
        assert_eq!(super::answer("Loading x\n@@{\"id\":5}\n"), Some(serde_json::json!({ "id": 5 })));
        assert_eq!(super::answer("no marker"), None);
    }
}
