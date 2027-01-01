//! Messages waiting their turn in an agent's thread, kept by the server and
//! started by it (operator, 2026-12-26: "if a thread has been submitted and
//! is waiting, closing the app shouldn't lose it and it should still run when
//! the prior run is done"). Until then the queue was the window's own memory:
//! closing it dropped every message waiting, and only an open window started
//! the next one.
//!
//! One file per person and thread, `<dir>/<owner>~<domain>.json`, changed
//! under a lock. Two keepers:
//!   the platform   `cove multiuser` (root), in $COVE_STATE_DIR/agent-queue,
//!                  a thread of the server (`platform`): it outlives every
//!                  window and session, and a restart picks the files up again
//!   this computer  its own Claude's threads (localagent.rs), in
//!                  ~/.local/state/cove/agent/queue, a helper process of its
//!                  own (`cove agent-queue`), so quitting the app leaves it
//!
//! A message starts once: what is being started is written down first
//! (`Starting`), and a keeper that died in between looks in the thread for
//! the turn before it starts one again.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::api::{AgentPick, QueueAsk, QueueView, QueuedAsk};

/// Where a message's words go in its prompt (`QueueAsk::wrap`).
pub const ASK: &str = crate::api::QUEUE_ASK;
/// The most messages one thread holds waiting.
const MOST: usize = 50;
/// How long a start may take before it is taken for lost: agent_run_as gives
/// the platform's R 180 s.
const START_SECS: i64 = 240;
/// Tries at starting a message before it waits for the person.
const TRIES: u32 = 6;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Waiting {
    #[serde(flatten)]
    ask: QueueAsk,
    at: i64,
    /// Run now: beside the run going.
    #[serde(default)]
    now: bool,
    #[serde(default)]
    tries: u32,
    #[serde(default)]
    next_at: i64,
    #[serde(default)]
    error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Starting {
    ids: Vec<String>,
    at: i64,
    /// The thread's runs when it was asked for: the turn is one not here.
    before: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    owner: String,
    domain: String,
    #[serde(default)]
    asks: Vec<Waiting>,
    #[serde(default)]
    starting: Option<Starting>,
    /// The last ids taken in: a message sent again after a lost answer is
    /// not queued twice.
    #[serde(default)]
    seen: Vec<String>,
}

/// One turn to start.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub owner: String,
    pub domain: String,
    pub prompt: String,
    pub model: String,
    pub cwd: Option<String>,
    pub mode: Option<String>,
    ids: Vec<String>,
}

/// The thread a queue waits on, as its keeper sees it.
pub trait Thread {
    /// A run is going, or was asked for and not yet begun.
    fn busy(&self) -> bool;
    /// Its newest runs' ids.
    fn runs(&self) -> Vec<String>;
    /// What run `id` was asked.
    fn asked(&self, id: &str) -> String;
    fn start(&self, t: &Turn) -> Result<String, String>;
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn file(dir: &Path, owner: &str, domain: &str) -> Result<PathBuf, String> {
    let owner_ok = !owner.is_empty() && !owner.starts_with('.') && owner.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c));
    if !owner_ok || !crate::host::is_host_name(domain) {
        return Err(format!("{domain}: not a thread"));
    }
    Ok(dir.join(format!("{owner}~{domain}.json")))
}

/// `f` on the kept queue, nobody else changing it meanwhile; written back,
/// whole, when it changed.
fn change<T>(dir: &Path, path: &Path, f: impl FnOnce(&mut Kept) -> T) -> Result<T, String> {
    let e = |e: std::io::Error| format!("the waiting messages could not be kept: {e}");
    if !dir.is_dir() {
        std::fs::create_dir_all(dir).map_err(e)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(e)?;
        }
    }
    let lock = std::fs::File::options().create(true).truncate(false).write(true).open(dir.join(".lock")).map_err(e)?;
    lock.lock().map_err(e)?;
    let was = match std::fs::read(path) {
        Ok(b) => b,
        Err(x) if x.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(x) => return Err(e(x)),
    };
    let mut k: Kept = if was.is_empty() { Kept::default() } else { serde_json::from_slice(&was).map_err(|x| format!("{}: {x}", path.display()))? };
    let out = f(&mut k);
    let is = serde_json::to_vec(&k).map_err(|x| x.to_string())?;
    if is != was && !(was.is_empty() && k.asks.is_empty()) {
        let new = path.with_extension("new");
        std::fs::write(&new, &is).and_then(|_| std::fs::rename(&new, path)).map_err(e)?;
    }
    Ok(out)
}

/// Answer `Query::AgentQueue`: "list" the messages waiting, "add" `ask`,
/// "drop", "up", "down" or "now" (run it beside the run going) the one named
/// `id`. Every one answers the queue as it is after.
pub fn answer(dir: &Path, owner: &str, domain: &str, op: &str, id: &str, ask: Option<QueueAsk>) -> Result<QueueView, String> {
    let domain = domain.trim().to_ascii_lowercase();
    let path = file(dir, owner, &domain)?;
    if op == "list" && !path.exists() {
        return Ok(QueueView::default());
    }
    change(dir, &path, |k| {
        k.owner = owner.to_owned();
        k.domain = domain.clone();
        let held: Vec<String> = k.starting.iter().flat_map(|s| s.ids.clone()).collect();
        // One being started is a turn already: it is neither moved nor dropped.
        let at = k.asks.iter().position(|a| a.ask.id == id).filter(|_| !held.iter().any(|h| h == id));
        match (op, ask, at) {
            ("list", ..) => {}
            ("add", Some(a), _) => {
                if a.text.trim().is_empty() || a.id.is_empty() {
                    return Err("say what you want done".to_owned());
                }
                if !k.seen.contains(&a.id) {
                    if k.asks.len() >= MOST {
                        return Err(format!("{MOST} messages are waiting already"));
                    }
                    k.seen.push(a.id.clone());
                    let over = k.seen.len().saturating_sub(4 * MOST);
                    k.seen.drain(..over);
                    k.asks.push(Waiting { ask: a, at: now(), ..Default::default() });
                }
            }
            // Gone already (it started, or another window dropped it): the
            // answer shows the queue without it.
            ("drop" | "up" | "down" | "now", _, None) => {}
            ("drop", _, Some(i)) => {
                k.asks.remove(i);
            }
            ("now", _, Some(i)) => {
                let a = &mut k.asks[i];
                (a.now, a.tries, a.next_at, a.error) = (true, 0, 0, String::new());
            }
            ("up", _, Some(i)) if i > 0 && !held.contains(&k.asks[i - 1].ask.id) => k.asks.swap(i, i - 1),
            ("down", _, Some(i)) if i + 1 < k.asks.len() => k.asks.swap(i, i + 1),
            ("up" | "down", ..) => {}
            (o, ..) => return Err(format!("{o}: not a queue operation")),
        }
        Ok(QueueView {
            asks: k
                .asks
                .iter()
                .map(|a| QueuedAsk { id: a.ask.id.clone(), text: a.ask.text.clone(), at: a.at, starting: a.now || held.contains(&a.ask.id), error: a.error.clone() })
                .collect(),
            pick: None,
        })
    })?
}

/// What each person last picked in a thread, in the thread's own folder:
/// `{"<owner>": {"model": "...", "mode": "..."}}`. Another client of the
/// thread reads it, and changes it by putting a whole new file in its place
/// (referral #1258). Per person: on a shared project nobody else's pick
/// turns a person's Ask into Auto.
const PICKED: &str = "picked.json";

fn picks(td: &Path) -> std::collections::BTreeMap<String, AgentPick> {
    std::fs::read(td.join(PICKED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Keep what `owner` picked; an empty field leaves what was kept. A thread
/// with no folder yet keeps nothing: the platform makes it, with the
/// permissions its runs need, when the first one starts.
#[cfg_attr(not(unix), allow(dead_code))]
fn keep_pick(td: &Path, owner: &str, said: AgentPick) -> Result<(), String> {
    use std::io::Write;
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mode_ok = said.mode.is_empty() || crate::project::modes::MODES.iter().any(|(m, _, _)| *m == said.mode);
    if !mode_ok || said.model.len() > 200 || said.model.chars().any(char::is_control) {
        return Err("not a model and mode Cove has".to_owned());
    }
    if !td.is_dir() {
        return Ok(());
    }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = picks(td);
    let was = all.get(owner).cloned().unwrap_or_default();
    let is = AgentPick {
        model: if said.model.is_empty() { was.model.clone() } else { said.model },
        mode: if said.mode.is_empty() { was.mode.clone() } else { said.mode },
    };
    if is == was {
        return Ok(());
    }
    all.insert(owner.to_owned(), is);
    let e = |e: std::io::Error| format!("the model and mode could not be kept: {e}");
    let json = serde_json::to_vec_pretty(&all).map_err(|x| x.to_string())?;
    // A new file, never one already there: root writes in a folder that is
    // not root's, and a link left under this name would be written through.
    let new = td.join(".picked.new");
    let _ = std::fs::remove_file(&new);
    std::fs::File::options().create_new(true).write(true).open(&new).and_then(|mut f| f.write_all(&json)).map_err(e)?;
    std::fs::rename(&new, td.join(PICKED)).map_err(e)
}

/// `answer` for a thread on the platform, with what `owner` last picked in
/// it. Exec's thread has no pick: finding its folder asks the platform's R.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn platform_answer(dir: &Path, owner: &str, domain: &str, op: &str, id: &str, ask: Option<QueueAsk>) -> Result<QueueView, String> {
    let domain = domain.trim().to_ascii_lowercase();
    let td = Path::new(super::HOST_RUNS).join("_domain").join(&domain);
    let mut v = if op == "pick" {
        // First, as it refuses what is not a person and a thread.
        let v = answer(dir, owner, &domain, "list", "", None)?;
        let a = ask.unwrap_or_default();
        keep_pick(&td, owner, AgentPick { model: a.model, mode: a.mode.unwrap_or_default() })?;
        v
    } else {
        answer(dir, owner, &domain, op, id, ask)?
    };
    v.pick = picks(&td).remove(owner);
    Ok(v)
}

/// Whether run `id` is the turn holding these words: the platform's thread
/// keeps the whole prompt, its paths perhaps respelled.
fn holds(asked: &str, text: &str) -> bool {
    let plain = |s: &str| s.split_whitespace().filter(|w| !w.contains('/')).collect::<Vec<_>>().join(" ");
    let words = plain(text);
    if words.is_empty() { asked.contains(text.trim()) } else { plain(asked).contains(&words) }
}

/// The next turn of the queue in `path` that may start now, written down as
/// being started. The messages waiting go together, as one turn, when they
/// were sent the same way (model, mode, folder); a "run now" goes alone.
fn claim(dir: &Path, path: &Path, th: &dyn Thread) -> Result<Option<Turn>, String> {
    // Read first without the lock's work: most looks find nothing to do.
    let runs = th.runs();
    let busy = th.busy();
    let t = now();
    change(dir, path, |k| {
        if let Some(s) = &k.starting {
            let first = k.asks.iter().find(|a| s.ids.contains(&a.ask.id)).map(|a| a.ask.text.clone()).unwrap_or_default();
            if runs.iter().any(|r| !s.before.contains(r) && holds(&th.asked(r), &first)) {
                let ids = s.ids.clone();
                k.asks.retain(|a| !ids.contains(&a.ask.id));
            } else if t - s.at < START_SECS {
                return None;
            }
            k.starting = None;
            // What it started counts as going: looked at again next time.
            return None;
        }
        let pick: Vec<Waiting> = match k.asks.iter().find(|a| a.now && a.next_at <= t) {
            Some(a) => vec![a.clone()],
            None if busy => return None,
            None => {
                let first = k.asks.first().filter(|a| a.next_at <= t)?.clone();
                let same = |a: &&Waiting| (&a.ask.model, &a.ask.mode, &a.ask.cwd) == (&first.ask.model, &first.ask.mode, &first.ask.cwd);
                k.asks.iter().take_while(same).cloned().collect()
            }
        };
        let last = &pick.last()?.ask;
        let words = consolidate(&pick.iter().map(|a| a.ask.text.clone()).collect::<Vec<_>>());
        let prompt = if last.wrap.contains(ASK) { last.wrap.replacen(ASK, &words, 1) } else { words };
        let ids: Vec<String> = pick.iter().map(|a| a.ask.id.clone()).collect();
        k.starting = Some(Starting { ids: ids.clone(), at: t, before: runs.clone() });
        Some(Turn { owner: k.owner.clone(), domain: k.domain.clone(), prompt, model: last.model.clone(), cwd: last.cwd.clone(), mode: last.mode.clone(), ids })
    })
}

/// What came of starting `turn`: its messages leave the queue, or stay with
/// why, tried again later and later, then held for the person.
fn settle(dir: &Path, path: &Path, turn: &Turn, r: &Result<String, String>) -> Result<(), String> {
    change(dir, path, |k| {
        k.starting = None;
        match r {
            Ok(_) => k.asks.retain(|a| !turn.ids.contains(&a.ask.id)),
            Err(e) => {
                for a in k.asks.iter_mut().filter(|a| turn.ids.contains(&a.ask.id)) {
                    a.tries += 1;
                    a.now = false;
                    a.error = e.chars().take(600).collect();
                    a.next_at = if a.tries >= TRIES { i64::MAX } else { now() + (20_i64 << a.tries) };
                }
            }
        }
    })
}

/// Look at one queue once: start its next turn if it may. Whether anything
/// is still waiting to be started without the person.
pub fn step(dir: &Path, path: &Path, th: &dyn Thread) -> Result<bool, String> {
    if let Some(turn) = claim(dir, path, th)? {
        let before = th.runs();
        let mut r = th.start(&turn);
        // An answer lost on the way (a timeout) is not a turn that did not
        // start: the thread says which.
        if r.is_err() {
            let first = change(dir, path, |k| k.asks.iter().find(|a| turn.ids.contains(&a.ask.id)).map(|a| a.ask.text.clone()))?.unwrap_or_default();
            if let Some(id) = th.runs().into_iter().find(|id| !before.contains(id) && holds(&th.asked(id), &first)) {
                r = Ok(id);
            }
        }
        settle(dir, path, &turn, &r)?;
    }
    Ok(ready(dir, path))
}

/// Whether anything in the queue at `path` will start without the person: a
/// message held after its last try, and those behind it, will not.
pub fn ready(dir: &Path, path: &Path) -> bool {
    change(dir, path, |k| k.starting.is_some() || k.asks.first().is_some_and(|a| a.next_at < i64::MAX) || k.asks.iter().any(|a| a.now)).unwrap_or(false)
}

/// The queues in `dir`: (file, owner, domain). One empty for an hour goes.
pub fn queues(dir: &Path) -> Vec<(PathBuf, String, String)> {
    let mut out = Vec::new();
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let Some(k) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()) else { continue };
        if !k.asks.is_empty() || k.starting.is_some() {
            out.push((p, k.owner, k.domain));
        } else if std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() > 3600) {
            let _ = std::fs::remove_file(&p);
        }
    }
    out
}

/// Asks sent while the agent was busy, as one turn: one ask as it was typed;
/// several, numbered, each kept whole and said to be its own request, so the
/// agent does each and answers each by its number (operator, 2026-11-29:
/// "consolidate them into one thread ... pass it along to the agent as
/// independent requests").
pub fn consolidate(asks: &[String]) -> String {
    let asks: Vec<&str> = asks.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).collect();
    match asks.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        many => {
            let mut out = format!(
                "These {} requests were sent one after another while you were busy. Each is its own request: do them in order, each fully, and report on each by its number.",
                many.len()
            );
            for (i, a) in many.iter().enumerate() {
                out.push_str(&format!("\n\n## Request {}\n\n{a}", i + 1));
            }
            out
        }
    }
}

/// The platform's keeper: every second, each queue looked at on a thread of
/// its own (a start takes the platform's R some seconds), one look at a
/// thread at a time.
#[cfg(unix)]
pub fn platform(dir: PathBuf, thread: impl Fn(&str, &str) -> Result<Box<dyn Thread>, String> + Send + Sync + 'static) {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};
    let thread = Arc::new(thread);
    let looking: Arc<Mutex<HashSet<String>>> = Arc::default();
    std::thread::spawn(move || loop {
        for (path, owner, domain) in queues(&dir) {
            // A domain shared by two people is one thread; an Exec thread is
            // each person's own.
            let key = if domain == "exec.ndexr.io" { format!("{owner}@{domain}") } else { domain.clone() };
            if !looking.lock().unwrap().insert(key.clone()) {
                continue;
            }
            let (dir, thread, looking) = (dir.clone(), thread.clone(), looking.clone());
            std::thread::spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| thread(&owner, &domain).and_then(|th| step(&dir, &path, &*th))));
                if let Ok(Err(e)) = r {
                    eprintln!("agent queue: {domain}: {e}");
                    std::thread::sleep(std::time::Duration::from_secs(30));
                }
                looking.lock().unwrap().remove(&key);
            });
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A thread with no agent: runs are (id, asked, going).
    #[derive(Default)]
    struct Fake {
        runs: Mutex<Vec<(String, String, bool)>>,
        refuse: Mutex<Option<String>>,
        /// Starts the turn, then loses the answer.
        lose: Mutex<bool>,
    }

    impl Fake {
        fn finish(&self) {
            self.runs.lock().unwrap().iter_mut().for_each(|r| r.2 = false);
        }
        fn asked_all(&self) -> Vec<String> {
            self.runs.lock().unwrap().iter().map(|r| r.1.clone()).collect()
        }
    }

    impl Thread for Fake {
        fn busy(&self) -> bool {
            self.runs.lock().unwrap().iter().any(|r| r.2)
        }
        fn runs(&self) -> Vec<String> {
            self.runs.lock().unwrap().iter().map(|r| r.0.clone()).collect()
        }
        fn asked(&self, id: &str) -> String {
            self.runs.lock().unwrap().iter().find(|r| r.0 == id).map(|r| r.1.clone()).unwrap_or_default()
        }
        fn start(&self, t: &Turn) -> Result<String, String> {
            if let Some(e) = self.refuse.lock().unwrap().clone() {
                return Err(e);
            }
            let mut r = self.runs.lock().unwrap();
            let id = format!("r{}", r.len() + 1);
            r.push((id.clone(), t.prompt.clone(), true));
            if *self.lose.lock().unwrap() { Err("timed out".into()) } else { Ok(id) }
        }
    }

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("cove-queue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }

    fn ask(id: &str, text: &str, model: &str) -> Option<QueueAsk> {
        Some(QueueAsk { id: id.into(), text: text.into(), wrap: format!("{ASK}\n---\nconsole"), model: model.into(), cwd: None, mode: Some("build".into()) })
    }
    fn texts(v: &QueueView) -> Vec<&str> {
        v.asks.iter().map(|a| a.text.as_str()).collect()
    }
    const D: &str = "a.example.org";

    #[test]
    fn it_waits_for_the_run_going_then_starts_once_with_nobody_watching() {
        let d = dir("waits");
        let th = Fake::default();
        th.runs.lock().unwrap().push(("r1".into(), "first".into(), true));
        answer(&d.0, "sam", D, "add", "", ask("a", "second", "opus")).unwrap();
        // Sent again after a lost answer: still one.
        let v = answer(&d.0, "sam", D, "add", "", ask("a", "second", "opus")).unwrap();
        assert_eq!(texts(&v), ["second"]);
        let (path, owner, domain) = queues(&d.0).remove(0);
        assert_eq!((owner.as_str(), domain.as_str()), ("sam", D));
        assert!(step(&d.0, &path, &th).unwrap(), "it is still waiting");
        assert_eq!(th.asked_all().len(), 1, "the run in front is going");
        th.finish();
        assert!(!step(&d.0, &path, &th).unwrap());
        assert_eq!(th.asked_all()[1], "second\n---\nconsole");
        th.finish();
        step(&d.0, &path, &th).unwrap();
        // And sent again after it started: not run twice.
        answer(&d.0, "sam", D, "add", "", ask("a", "second", "opus")).unwrap();
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 2);
        assert!(queues(&d.0).is_empty());
    }

    #[test]
    fn several_go_together_unless_sent_another_way() {
        let d = dir("together");
        let th = Fake::default();
        for (i, t, m) in [("a", "one", "opus"), ("b", "two", "opus"), ("c", "three", "sonnet")] {
            answer(&d.0, "sam", D, "add", "", ask(i, t, m)).unwrap();
        }
        let path = queues(&d.0).remove(0).0;
        step(&d.0, &path, &th).unwrap();
        let first = th.asked_all().remove(0);
        assert!(first.contains("## Request 1\n\none") && first.contains("## Request 2\n\ntwo") && !first.contains("three"));
        assert_eq!(first.matches("console").count(), 1, "what goes around the words goes once");
        assert_eq!(texts(&answer(&d.0, "sam", D, "list", "", None).unwrap()), ["three"]);
    }

    #[test]
    fn moved_dropped_and_run_beside_the_run_going() {
        let d = dir("moved");
        let th = Fake::default();
        th.runs.lock().unwrap().push(("r1".into(), "going".into(), true));
        for (i, t) in [("a", "one"), ("b", "two"), ("c", "three")] {
            answer(&d.0, "sam", D, "add", "", ask(i, t, "opus")).unwrap();
        }
        assert_eq!(texts(&answer(&d.0, "sam", D, "up", "c", None).unwrap()), ["one", "three", "two"]);
        assert_eq!(texts(&answer(&d.0, "sam", D, "down", "a", None).unwrap()), ["three", "one", "two"]);
        assert_eq!(texts(&answer(&d.0, "sam", D, "drop", "a", None).unwrap()), ["three", "two"]);
        assert!(answer(&d.0, "sam", D, "now", "b", None).unwrap().asks[1].starting);
        step(&d.0, &queues(&d.0).remove(0).0, &th).unwrap();
        assert_eq!(th.asked_all()[1], "two\n---\nconsole");
        assert_eq!(texts(&answer(&d.0, "sam", D, "list", "", None).unwrap()), ["three"]);
        assert!(answer(&d.0, "sam", D, "explode", "", None).is_err());
        assert!(answer(&d.0, "../sam", D, "list", "", None).is_err());
        assert!(answer(&d.0, "sam", "../../etc", "list", "", None).is_err());
    }

    #[test]
    fn one_that_cannot_start_stays_with_why() {
        let d = dir("refused");
        let th = Fake::default();
        *th.refuse.lock().unwrap() = Some("the database did not answer".into());
        answer(&d.0, "sam", D, "add", "", ask("a", "one", "opus")).unwrap();
        let path = queues(&d.0).remove(0).0;
        assert!(step(&d.0, &path, &th).unwrap(), "tried again later");
        let v = answer(&d.0, "sam", D, "list", "", None).unwrap();
        assert_eq!(v.asks[0].error, "the database did not answer");
        *th.refuse.lock().unwrap() = None;
        step(&d.0, &path, &th).unwrap();
        assert!(th.asked_all().is_empty(), "not before its time");
        answer(&d.0, "sam", D, "now", "a", None).unwrap();
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 1);
    }

    #[test]
    fn a_lost_answer_or_a_restart_while_starting_does_not_run_it_twice() {
        let d = dir("lost");
        let th = Fake::default();
        *th.lose.lock().unwrap() = true;
        answer(&d.0, "sam", D, "add", "", ask("a", "one in /home/sam/x", "opus")).unwrap();
        let path = queues(&d.0).remove(0).0;
        step(&d.0, &path, &th).unwrap();
        th.finish();
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 1);
        // The server stops right after writing the start down...
        answer(&d.0, "sam", D, "add", "", ask("b", "two", "opus")).unwrap();
        let turn = claim(&d.0, &path, &th).unwrap().unwrap();
        assert!(answer(&d.0, "sam", D, "drop", "b", None).unwrap().asks[0].starting, "a turn already: not dropped");
        // ...the next one waits for that start, and finds it in the thread.
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 1);
        let _ = th.start(&turn);
        th.finish();
        step(&d.0, &path, &th).unwrap();
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 2);
        assert!(queues(&d.0).is_empty());
        // One that never got there is started after START_SECS.
        answer(&d.0, "sam", D, "add", "", ask("c", "three", "opus")).unwrap();
        claim(&d.0, &path, &th).unwrap().unwrap();
        change(&d.0, &path, |k| k.starting.as_mut().unwrap().at -= START_SECS).unwrap();
        step(&d.0, &path, &th).unwrap();
        step(&d.0, &path, &th).unwrap();
        assert_eq!(th.asked_all().len(), 3);
    }

    #[test]
    fn a_pick_is_kept_per_person_in_the_threads_folder() {
        let d = dir("picked");
        let p = |model: &str, mode: &str| AgentPick { model: model.into(), mode: mode.into() };
        keep_pick(&d.0, "sam", p("sub-opus", "ask")).unwrap();
        assert!(!d.0.exists(), "a thread with no folder is not given one");
        std::fs::create_dir_all(&d.0).unwrap();
        keep_pick(&d.0, "sam", p("sub-opus", "ask")).unwrap();
        keep_pick(&d.0, "ann", p("", "build")).unwrap();
        keep_pick(&d.0, "sam", p("sub-sonnet", "")).unwrap();
        assert_eq!(picks(&d.0).remove("sam"), Some(p("sub-sonnet", "ask")), "one field leaves the other");
        assert_eq!(picks(&d.0).remove("ann"), Some(p("", "build")), "nobody else's changes");
        assert!(keep_pick(&d.0, "sam", p("", "everything")).is_err());
        assert!(keep_pick(&d.0, "sam", p("a\nb", "")).is_err());
    }

    #[test]
    fn queued_asks_go_as_one_turn_of_numbered_requests() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(consolidate(&s(&["  one "])), "one");
        assert_eq!(consolidate(&[]), "");
        let two = consolidate(&s(&["one", "two"]));
        assert!(two.starts_with("These 2 requests") && two.ends_with("## Request 2\n\ntwo"));
    }
}
