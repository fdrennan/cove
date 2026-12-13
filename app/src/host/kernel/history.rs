//! One line per console request in the project's `.cove/run/history.jsonl`
//! (referral #1032, dream.exec.ndexr.io; vision parts 4 and 11): what ran,
//! in which language, from where, between when, and how it ended. How the
//! consoles run is unchanged; this is the base that per-plot provenance and
//! reproduction build on. `.cove/run/` is never committed.

use std::io::Write;
use std::path::{Path, PathBuf};

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    Ok,
    /// It said an error (the driver's ERR).
    Error,
    Interrupted,
    /// The session ended or was restarted under it.
    Stopped,
}

impl End {
    fn word(self) -> &'static str {
        match self {
            End::Ok => "ok",
            End::Error => "error",
            End::Interrupted => "interrupted",
            End::Stopped => "stopped",
        }
    }
}

/// A request sent and not yet settled.
#[derive(Debug)]
pub(super) struct Asked {
    pub project: PathBuf,
    pub lang: &'static str,
    pub sha256: String,
    pub lines: usize,
    pub started: f64,
    pub cwd: String,
    pub modules: String,
    pub end: End,
}

impl Asked {
    pub fn new(project: &str, lang: &'static str, code: &str, cwd: &str, modules: &str) -> Asked {
        Asked {
            project: PathBuf::from(project),
            lang,
            sha256: sha256(code.as_bytes()),
            lines: code.lines().count(),
            started: now(),
            cwd: cwd.to_owned(),
            modules: modules.to_owned(),
            end: End::Ok,
        }
    }

    /// Its line, ended at `ended`; `record` is .cove/record.json's sha256
    /// then, "" without one.
    fn line(&self, ended: f64, record: &str) -> String {
        serde_json::json!({
            "language": self.lang,
            "code_sha256": self.sha256,
            "lines": self.lines,
            "started": round(self.started),
            "ended": round(ended),
            "end": self.end.word(),
            "cwd": self.cwd,
            "modules": self.modules,
            "record_sha256": record,
        })
        .to_string()
    }

    /// Appended to the project's history; a folder that is no Cove project
    /// (no `.cove/`) gets nothing.
    pub fn settle(self) {
        let cove = self.project.join(".cove");
        if !cove.is_dir() {
            return;
        }
        let record = std::fs::read(cove.join(crate::host::record::FILE)).map(|b| sha256(&b)).unwrap_or_default();
        let line = self.line(now(), &record);
        let _ = append(&cove.join("run"), &line);
    }
}

fn append(run: &Path, line: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(run)?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(run.join("history.jsonl"))?;
    f.write_all(format!("{line}\n").as_bytes())
}

fn sha256(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Unix seconds to the millisecond.
fn round(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_settles_as_one_line_in_a_cove_project_only() {
        let d = std::env::temp_dir().join(format!("cove-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Asked::new(d.to_str().unwrap(), "r", "x <- 1", "/w", "env/r").settle();
        assert!(!d.join(".cove").exists(), "a folder that is no project got a .cove/");
        std::fs::create_dir_all(d.join(".cove")).unwrap();
        std::fs::write(d.join(".cove").join("record.json"), "{}").unwrap();
        let mut a = Asked::new(d.to_str().unwrap(), "python", "print(1)\nprint(2)", "/w", "env/py");
        a.end = End::Interrupted;
        a.settle();
        Asked::new(d.to_str().unwrap(), "r", "y <- 2", "/w", "env/r").settle();
        let text = std::fs::read_to_string(d.join(".cove/run/history.jsonl")).unwrap();
        let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["language"], "python");
        assert_eq!(rows[0]["end"], "interrupted");
        assert_eq!(rows[0]["lines"], 2);
        assert_eq!(rows[0]["code_sha256"], sha256(b"print(1)\nprint(2)"));
        assert_eq!(rows[0]["record_sha256"], sha256(b"{}"));
        assert_eq!(rows[1]["end"], "ok");
        assert!(rows[1]["ended"].as_f64().unwrap() >= rows[1]["started"].as_f64().unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }
}
