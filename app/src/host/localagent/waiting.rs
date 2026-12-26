//! This computer's own waiting messages (host/queue.rs): kept beside its
//! threads, started by `cove agent-queue`, a process of its own, so a message
//! sent before quitting Cove still runs when the run in front ends. One
//! helper at a time, gone when nothing waits and nothing it started runs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::api::{QueueAsk, QueueView};
use crate::host::queue;

const OWNER: &str = "me";

fn dir() -> PathBuf {
    super::root().join("queue")
}

pub fn answer(domain: &str, op: &str, id: &str, ask: Option<QueueAsk>) -> Result<QueueView, String> {
    // The project it was sent in: another may be open when its turn comes.
    let ask = ask.map(|mut a| {
        a.cwd = a.cwd.filter(|c| !c.trim().is_empty()).or_else(|| Some(crate::host::project_dir(&crate::host::saved_settings())));
        a
    });
    let v = queue::answer(&dir(), OWNER, domain, op, id, ask)?;
    // Asked again on every look, so messages left from before this computer
    // restarted start once Cove is open again.
    if v.asks.iter().any(|a| a.error.is_empty()) {
        helper()?;
    }
    Ok(v)
}

/// The helper's own lock, held while it runs.
fn only_one() -> Option<std::fs::File> {
    std::fs::create_dir_all(dir()).ok()?;
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(dir().join(".helper")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

fn helper() -> Result<(), String> {
    match only_one() {
        // Free: let go of it for the helper to take.
        Some(f) => drop(f),
        None => return Ok(()),
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.arg("agent-queue").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: ending Cove's leaves it.
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not start the queue's helper: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

struct Here(PathBuf);

impl queue::Thread for Here {
    fn busy(&self) -> bool {
        super::going(&self.0) > 0
    }
    fn runs(&self) -> Vec<String> {
        let ids = super::prompts(&self.0);
        ids[ids.len().saturating_sub(40)..].to_vec()
    }
    fn asked(&self, id: &str) -> String {
        std::fs::read_to_string(self.0.join(format!("{id}.prompt"))).unwrap_or_default()
    }
    fn start(&self, t: &queue::Turn) -> Result<String, String> {
        if !super::agent_usable(&t.model) {
            return Err(super::agent_why_not(&t.model));
        }
        super::run(&t.domain, &t.prompt, &t.model, t.cwd.as_deref(), t.mode.as_deref(), false)
    }
}

/// `cove agent-queue`.
pub fn cli() -> i32 {
    loop {
        let Some(lock) = only_one() else { return 0 };
        let mut mine: Vec<PathBuf> = Vec::new();
        loop {
            let mut more = false;
            for (path, _, domain) in queue::queues(&dir()) {
                let td = super::thread(&domain);
                if !mine.contains(&td) {
                    mine.push(td.clone());
                }
                more |= queue::step(&dir(), &path, &Here(td)).unwrap_or(false);
            }
            // A model reached through this process (secrets/gateway.rs) needs
            // it until its turn ends.
            if !more && !mine.iter().any(|td: &PathBuf| super::going(Path::new(td)) > 0) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        drop(lock);
        // One added as this was leaving: its sender saw the lock held.
        if !queue::queues(&dir()).iter().any(|(p, ..)| queue::ready(&dir(), p)) {
            return 0;
        }
    }
}
