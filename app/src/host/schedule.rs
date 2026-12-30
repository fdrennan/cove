//! Commands a project runs on a schedule (operator, 2026-12-30, from a list of
//! what companies need before they can use Cove: "scheduled reporting and
//! pipelines ... with execution alerts"). A report rendered every Monday, a
//! table refreshed every hour.
//!
//! What runs is the project's own file, `.cove/schedules.json`, so it is saved,
//! reviewed and moved with the project. What happened is under `.cove/run/`,
//! which git ignores:
//!
//!   .cove/run/schedules/<id>/fired        when it last came due (unix seconds)
//!   .cove/run/schedules/<id>/going        locked while a run goes
//!   .cove/run/schedules/<id>/<at>.json    a run (`ScheduleRun`)
//!   .cove/run/schedules/<id>/<at>.log     its output
//!
//! A schedule runs only where a person said so: `projects.json` in their
//! ~/.local/state/cove/schedules lists the folders this machine looks at. A
//! project cloned or copied brings its schedules along, switched on nowhere.
//!
//! Who looks (`tick`): every `cove serve` and desktop window for its person,
//! and `cove multiuser` for everyone who has that list, as them, so a report
//! is made with every window closed. Two looking at once is one run: a lock.
//! A run is a process of its own (`cove schedule run`), so a restarted server
//! leaves it going. What came due while the machine was off runs once.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use jiff::{civil::Date, tz::TimeZone, Timestamp, Zoned};

use crate::api::{Schedule, ScheduleRow, ScheduleRun, Schedules};
use crate::project::cron::{self, Cron};

const FILE: &str = ".cove/schedules.json";
const RUNS: &str = ".cove/run/schedules";
/// Runs kept of each schedule, their output with them.
const KEEP: usize = 50;
/// The most schedules of one project.
const MOST: usize = 50;
/// A run with no limit of its own still ends.
const LONGEST_MIN: u32 = 24 * 60;

fn now() -> i64 {
    Timestamp::now().as_second()
}

// ── what is kept ────────────────────────────────────────────────────────────

fn state() -> PathBuf {
    PathBuf::from(super::home()).join(".local/state/cove/schedules")
}

/// The person's list of folders looked at here. `cove multiuser` asks only
/// whether it is there.
pub fn list_in(home: &Path) -> PathBuf {
    home.join(".local/state/cove/schedules/projects.json")
}

fn put(path: &Path, text: &[u8]) -> Result<(), String> {
    let e = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(e)?;
    let new = path.with_extension(format!("new{}", std::process::id()));
    std::fs::write(&new, text).and_then(|_| std::fs::rename(&new, path)).map_err(e)
}

fn projects() -> Vec<String> {
    std::fs::read(list_in(Path::new(&super::home()))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn look_at(root: &Path, on: bool) -> Result<(), String> {
    let dir = root.display().to_string();
    let mut all = projects();
    if all.contains(&dir) == on {
        return Ok(());
    }
    all.retain(|p| *p != dir);
    if on {
        all.push(dir);
    }
    put(&list_in(Path::new(&super::home())), &serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?)
}

fn read(root: &Path) -> Result<Vec<Schedule>, String> {
    match std::fs::read(root.join(FILE)) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{FILE} cannot be read: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{FILE}: {e}")),
    }
}

fn write(root: &Path, all: &[Schedule]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
    put(&root.join(FILE), (text + "\n").as_bytes())
}

/// An id is a folder's name: nothing in it may leave the folder.
fn dir_of(root: &Path, id: &str) -> Result<PathBuf, String> {
    let ok = !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok { Ok(root.join(RUNS).join(id)) } else { Err(format!("{id:?} is not a schedule")) }
}

fn fired(dir: &Path) -> Option<i64> {
    std::fs::read_to_string(dir.join("fired")).ok()?.trim().parse().ok()
}

fn runs(dir: &Path) -> Vec<ScheduleRun> {
    let mut all: Vec<ScheduleRun> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    all
}

/// The lock a run holds while it goes; None: one is going.
fn hold(dir: &Path) -> Result<Option<std::fs::File>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(dir.join("going")).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(f.try_lock().is_ok().then_some(f))
}

// ── when ────────────────────────────────────────────────────────────────────

fn zone(name: &str) -> Result<TimeZone, String> {
    TimeZone::get(name.trim()).map_err(|_| format!("{name:?} is not a time zone: write it like Europe/Paris or America/New_York"))
}

fn here() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

/// The moments of `day` that run. A time the clocks skip in spring comes an
/// hour later; one they repeat in autumn runs the first time.
fn moments(c: &Cron, tz: &TimeZone, day: Date) -> Vec<i64> {
    if !c.on_day(day.month() as u32, day.day() as u32, day.weekday().to_sunday_zero_offset() as u32) {
        return Vec::new();
    }
    c.times().filter_map(|(h, m)| day.at(h, m, 0, 0).to_zoned(tz.clone()).ok()).map(|z| z.timestamp().as_second()).collect()
}

fn day_at(tz: &TimeZone, t: i64) -> Option<Date> {
    Some(Timestamp::from_second(t).ok()?.to_zoned(tz.clone()).date())
}

/// The first moment after `t`; None within nine years (29 February, over a
/// century that has none, is eight).
fn next(c: &Cron, tz: &TimeZone, t: i64) -> Option<i64> {
    let mut day = day_at(tz, t)?;
    for _ in 0..366 * 9 {
        if let Some(n) = moments(c, tz, day).into_iter().filter(|n| *n > t).min() {
            return Some(n);
        }
        day = day.tomorrow().ok()?;
    }
    None
}

/// The last moment after `since` and not after `t`: what is due, however many
/// were missed before it.
fn due(c: &Cron, tz: &TimeZone, since: i64, t: i64) -> Option<i64> {
    let first = day_at(tz, since)?;
    let mut day = day_at(tz, t)?;
    while day >= first {
        if let Some(n) = moments(c, tz, day).into_iter().filter(|n| *n > since && *n <= t).max() {
            return Some(n);
        }
        day = day.yesterday().ok()?;
    }
    None
}

fn moment_words(tz: &TimeZone, t: i64) -> String {
    Timestamp::from_second(t).map(|x| Zoned::new(x, tz.clone()).strftime("%a %-d %b %H:%M").to_string()).unwrap_or_default()
}

// ── what a person asks ──────────────────────────────────────────────────────

pub fn view(path: &str) -> Result<Schedules, String> {
    let root = super::resolve(path)?;
    let looked = projects().contains(&root.display().to_string());
    let t = now();
    let rows = read(&root)?
        .into_iter()
        .map(|s| {
            let dir = dir_of(&root, &s.id)?;
            let tz = zone(&s.zone);
            let going = hold(&dir)?.is_none();
            let mut runs = runs(&dir);
            runs.truncate(10);
            for (i, r) in runs.iter_mut().enumerate() {
                r.words = tz.as_ref().map(|z| moment_words(z, r.at)).unwrap_or_default();
                // The computer went down with it, or it was killed: nothing holds it now.
                if r.ended == 0 && !(going && i == 0) {
                    r.note = "it was cut off: the computer or Cove's own process stopped".into();
                    r.ended = r.at;
                }
            }
            let next = match (&tz, cron::parse(&s.when)) {
                (Ok(z), Ok(c)) if s.on && looked => next(&c, z, t).map(|n| moment_words(z, n)).unwrap_or_default(),
                _ => String::new(),
            };
            let wrong = cron::parse(&s.when).err().or(tz.err()).unwrap_or_default();
            Ok(ScheduleRow { spec: s, next, wrong, going, runs })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Schedules { rows, looked, zone: here(), alerts: alerts().map(|u| host_of(&u)).unwrap_or_default() })
}

/// "save" (a new one has no id), "drop", "run" it now, "stop" the run going,
/// "here": let this machine run the project's schedules.
pub fn act(path: &str, op: &str, id: &str, spec: Option<&Schedule>) -> Result<Schedules, String> {
    let root = super::resolve(path)?;
    let mut all = read(&root)?;
    let known = all.iter().position(|s| s.id == id);
    match (op, spec, known) {
        ("save", Some(s), _) => {
            let mut s = s.clone();
            (s.name, s.command) = (s.name.trim().to_owned(), s.command.trim().to_owned());
            if s.command.is_empty() {
                return Err("Give it a command to run.".into());
            }
            if s.name.is_empty() {
                s.name = s.command.lines().next().unwrap_or_default().chars().take(60).collect();
            }
            s.when = s.when.split_whitespace().collect::<Vec<_>>().join(" ");
            cron::parse(&s.when)?;
            zone(&s.zone)?;
            match all.iter().position(|a| a.id == s.id) {
                Some(i) => all[i] = s.clone(),
                None => {
                    if all.len() >= MOST {
                        return Err(format!("A project has at most {MOST} schedules."));
                    }
                    s.id = new_id(&s.name, &all);
                    all.push(s.clone());
                }
            }
            // From now on: a time already past today is not made up for.
            put(&dir_of(&root, &s.id)?.join("fired"), now().to_string().as_bytes())?;
            write(&root, &all)?;
            look_at(&root, true)?;
        }
        ("drop", _, Some(i)) => {
            let dir = dir_of(&root, id)?;
            if hold(&dir)?.is_none() {
                return Err("It is running. Stop it first.".into());
            }
            all.remove(i);
            write(&root, &all)?;
            let _ = std::fs::remove_dir_all(&dir);
            if all.is_empty() {
                look_at(&root, false)?;
            }
        }
        ("run", _, Some(_)) => {
            let dir = dir_of(&root, id)?;
            if hold(&dir)?.is_none() {
                return Err("It is running already.".into());
            }
            launch(&root, id, "you")?;
            // Its first line of record, so the answer shows it going.
            let until = Instant::now() + Duration::from_secs(3);
            while hold(&dir)?.is_some() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        ("stop", _, Some(_)) => std::fs::write(dir_of(&root, id)?.join("stop"), "").map_err(|e| e.to_string())?,
        ("here", ..) => {
            for s in &all {
                put(&dir_of(&root, &s.id)?.join("fired"), now().to_string().as_bytes())?;
            }
            look_at(&root, true)?;
        }
        (_, _, None) if op != "save" => return Err("That schedule is gone.".into()),
        _ => return Err(format!("{op}: not something a schedule does")),
    }
    view(path)
}

fn new_id(name: &str, all: &[Schedule]) -> String {
    let base: String = name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-").chars().take(28).collect();
    let base = match base.trim_matches('-') {
        "" => "schedule".to_owned(),
        b => b.to_owned(),
    };
    // Past the ones there are, and never one just dropped: its runs are not this one's.
    (0..).map(|n| if n == 0 { base.clone() } else { format!("{base}-{n}") }).find(|i| all.iter().all(|s| s.id != *i)).unwrap_or(base)
}

pub fn log(path: &str, id: &str, at: i64) -> Result<crate::api::FileText, String> {
    let p = dir_of(&super::resolve(path)?, id)?.join(format!("{at}.log"));
    if !p.is_file() {
        return Ok(Default::default());
    }
    Ok(crate::api::FileText { path: p.display().to_string(), text: super::tail_text(&p, 64 * 1024)? })
}

// ── alerts ──────────────────────────────────────────────────────────────────
//
// A web address that takes {"text": "..."}: Slack's, Mattermost's and Teams'
// incoming webhooks do. It is a key to somebody's channel, so it is kept in
// the person's home (0600), never in the project, and never sent back whole.

fn alerts_file() -> PathBuf {
    PathBuf::from(super::home()).join(".config/cove/alerts")
}

fn alerts() -> Option<String> {
    std::fs::read_to_string(alerts_file()).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let h = rest.split(['/', '?', '#']).next().unwrap_or_default();
    h.rsplit('@').next().unwrap_or_default().to_owned()
}

/// Keep `url`, once a test message has gone to it; "" stops the alerts.
pub fn set_alerts(url: &str) -> Result<String, String> {
    let url = url.trim();
    if url.is_empty() {
        let _ = std::fs::remove_file(alerts_file());
        return Ok(String::new());
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) || host_of(url).is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Paste the whole webhook address, starting with https://".into());
    }
    tell(url, "Cove can reach this channel. Scheduled runs that fail are said here.")?;
    let f = alerts_file();
    put(&f, b"")?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, url).map_err(|e| e.to_string())?;
    Ok(host_of(url))
}

fn tell(url: &str, text: &str) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let body = serde_json::json!({ "text": text }).to_string();
    // The error names the host alone: the rest of the address is the key.
    let r = agent.post(url).header("Content-Type", "application/json").send(body);
    r.map(|_| ()).map_err(|e| match e {
        ureq::Error::StatusCode(c) => format!("{} answered {c}", host_of(url)),
        _ => format!("{} could not be reached", host_of(url)),
    })
}

// ── running ─────────────────────────────────────────────────────────────────

/// Look once at every project the person's list names, and start what is due.
pub fn tick() {
    let all = projects();
    if all.is_empty() {
        return;
    }
    // One looker at a time: what one starts is written down before the next looks.
    let Ok(f) = std::fs::File::options().create(true).truncate(false).write(true).open(state().join(".tick")) else { return };
    if f.try_lock().is_err() {
        return;
    }
    for p in all {
        let root = PathBuf::from(&p);
        for s in read(&root).unwrap_or_default().into_iter().filter(|s| s.on) {
            if let Err(e) = one(&root, &s, now()) {
                eprintln!("schedule: {p}: {}: {e}", s.name);
            }
        }
    }
}

fn one(root: &Path, s: &Schedule, t: i64) -> Result<(), String> {
    let dir = dir_of(root, &s.id)?;
    let (c, tz) = (cron::parse(&s.when)?, zone(&s.zone)?);
    let mark = |t: i64| put(&dir.join("fired"), t.to_string().as_bytes());
    // Never seen here (the file was edited by hand, or its runs were cleared).
    let Some(last) = fired(&dir) else { return mark(t) };
    let Some(at) = due(&c, &tz, last, t) else { return Ok(()) };
    // Written down first: a run that cannot start is not tried every 20 s.
    mark(t)?;
    if hold(&dir)?.is_none() {
        let r = ScheduleRun { at: t, ended: t, by: "schedule".into(), note: "not started: the run before it was still going".into(), ..Default::default() };
        return keep(&dir, &r);
    }
    launch(root, &s.id, if t - at > 600 { "late" } else { "schedule" })
}

fn keep(dir: &Path, r: &ScheduleRun) -> Result<(), String> {
    put(&dir.join(format!("{}.json", r.at)), &serde_json::to_vec_pretty(r).map_err(|e| e.to_string())?)
}

/// `cove schedule run`, a process of its own.
fn launch(root: &Path, id: &str, by: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Replaced by an update since this process began: the new one is there.
    let exe = PathBuf::from(exe.display().to_string().trim_end_matches(" (deleted)"));
    let mut cmd = Command::new(exe);
    cmd.args(["schedule", "run"]).arg(root).args([id, by]).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    let mut child = cmd.spawn().map_err(|e| format!("could not start it: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn script(root: &Path, s: &Schedule, exit_file: &Path) -> String {
    let lang = super::apps::language(root).0;
    format!(
        r#"exit_file={exit}
{load}
if [ -r .cove/{vars} ]; then set -a; . ./.cove/{vars}; set +a; fi
set +eu
(
{command}
)
code=$?
say "exited $code"
exit "$code"
"#,
        exit = crate::api::shell_quote(&exit_file.display().to_string()),
        load = super::slurm::load_stack(&s.modules, &lang),
        vars = crate::ui::ide::settings_tab::VARS,
        command = s.command,
    )
}

/// One run, from its first line of record to its alert. Its exit code.
fn run(root: &Path, id: &str, by: &str) -> Result<i32, String> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    let s = read(root)?.into_iter().find(|s| s.id == id).ok_or("that schedule is gone")?;
    let dir = dir_of(root, id)?;
    let Some(_going) = hold(&dir)? else { return Err("it is running already".into()) };
    let _ = std::fs::remove_file(dir.join("stop"));
    let before = runs(&dir);
    // A second run within the second is the next one's.
    let at = now().max(before.first().map_or(0, |r| r.at + 1));
    let mut r = ScheduleRun { at, by: by.to_owned(), commit: super::slurm::commit_of(root), command: s.command.clone(), modules: s.modules.clone(), ..Default::default() };
    keep(&dir, &r)?;
    for old in before.iter().skip(KEEP - 1) {
        for ext in ["json", "log"] {
            let _ = std::fs::remove_file(dir.join(format!("{}.{ext}", old.at)));
        }
    }
    let out = std::fs::File::create(dir.join(format!("{at}.log"))).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/bin/bash");
    // The person's own environment, not Cove's: its token is not theirs to run with.
    cmd.arg("-c").arg(script(root, &s, Path::new("/dev/null"))).current_dir(root).env_clear();
    cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin").env("HOME", super::home()).env("TERM", "dumb").env("NO_COLOR", "1").env("COVE_SCHEDULE", id);
    for (k, v) in std::env::vars().filter(|(k, _)| matches!(k.as_str(), "USER" | "LOGNAME" | "LANG" | "SHELL") || PASSED.contains(&k.to_ascii_uppercase().as_str())) {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::null()).stdout(out.try_clone().map_err(|e| e.to_string())?).stderr(out).process_group(0);
    let began = Instant::now();
    let limit = Duration::from_secs(60 * u64::from(if s.minutes == 0 { LONGEST_MIN } else { s.minutes.min(LONGEST_MIN) }));
    let ended = cmd.spawn().map_err(|e| format!("bash: {e}")).and_then(|mut child| loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break Ok(st);
        }
        let stopped = dir.join("stop").exists();
        if stopped || began.elapsed() > limit {
            r.note = if stopped { "stopped".into() } else { format!("ended after its limit of {} min", limit.as_secs() / 60) };
            let group = -(child.id() as i32);
            unsafe { libc::kill(group, libc::SIGTERM) };
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until && !matches!(child.try_wait(), Ok(Some(_))) {
                std::thread::sleep(Duration::from_millis(100));
            }
            unsafe { libc::kill(group, libc::SIGKILL) };
            break child.wait().map_err(|e| e.to_string());
        }
        std::thread::sleep(Duration::from_millis(250));
    });
    let _ = std::fs::remove_file(dir.join("stop"));
    match ended {
        Ok(st) => r.exit = Some(st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0))),
        Err(e) => (r.exit, r.note) = (Some(127), e),
    }
    r.ended = now().max(at);
    if s.alert {
        if let (Some(text), Some(url)) = (alert(root, &s, &r, before.iter().find(|b| b.exit.is_some())), alerts()) {
            r.alert = match tell(&url, &text) {
                Ok(()) => format!("said to {}", host_of(&url)),
                Err(e) => format!("the alert was not sent: {e}"),
            };
        }
    }
    keep(&dir, &r)?;
    Ok(r.exit.unwrap_or(1))
}

/// What reaches a run from the server: the way out through a company's proxy,
/// and the core counts of a person's limits.
const PASSED: [&str; 8] = ["HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "ALL_PROXY", "CARGO_BUILD_JOBS", "MAKEFLAGS", "JULIA_NUM_THREADS", "OMP_NUM_THREADS"];

/// What to say of a run, if anything: each failure, and the first success
/// after one. Never its output, which may hold what the channel may not see.
fn alert(root: &Path, s: &Schedule, r: &ScheduleRun, before: Option<&ScheduleRun>) -> Option<String> {
    let project = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if r.good() {
        return before.is_some_and(|b| !b.good()).then(|| format!("{} works again ({project}).", s.name));
    }
    // A person who pressed Stop knows.
    if r.note == "stopped" {
        return None;
    }
    let why = if r.note.is_empty() { format!("exit {}", r.exit.unwrap_or(1)) } else { r.note.clone() };
    Some(format!("{} failed ({project}): {why}. Its output is in Cove: Jobs, Schedules.", s.name))
}

/// `cove schedule tick`, and `cove schedule run <project> <id> [by]`.
pub fn cli(args: &[String]) -> i32 {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["tick"] => {
            tick();
            0
        }
        ["run", dir, id, by @ ..] => match run(Path::new(dir), id, by.first().unwrap_or(&"you")) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("schedule: {e}");
                1
            }
        },
        _ => {
            eprintln!("cove schedule run <project folder> <id>\ncove schedule tick");
            2
        }
    }
}

/// How often a window's or a server's Cove looks.
pub const EVERY: Duration = Duration::from_secs(20);

/// Look for as long as this process lives.
pub fn keeper() {
    std::thread::spawn(|| loop {
        let _ = std::panic::catch_unwind(tick);
        std::thread::sleep(EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        s.parse::<Zoned>().unwrap().timestamp().as_second()
    }

    #[test]
    fn it_comes_due_by_the_clock_on_the_wall() {
        let paris = zone("Europe/Paris").unwrap();
        let c = cron::parse("0 7 * * 1-5").unwrap();
        // Friday after seven: Monday. Across the change of clocks it is still 07:00.
        assert_eq!(next(&c, &paris, at("2026-03-27T07:00:00[Europe/Paris]")), Some(at("2026-03-30T07:00:00[Europe/Paris]")));
        // 02:30 does not exist on 29 March and comes twice on 25 October: once each.
        let night = cron::parse("30 2 * * *").unwrap();
        assert_eq!(next(&night, &paris, at("2026-03-28T12:00:00[Europe/Paris]")), Some(at("2026-03-29T03:30:00[Europe/Paris]")));
        let first = next(&night, &paris, at("2026-10-24T12:00:00[Europe/Paris]")).unwrap();
        assert_eq!(first, at("2026-10-25T02:30:00+02:00[Europe/Paris]"));
        assert_eq!(next(&night, &paris, first), Some(at("2026-10-26T02:30:00[Europe/Paris]")));
        let leap = cron::parse("0 0 29 2 *").unwrap();
        assert_eq!(next(&leap, &TimeZone::UTC, at("2026-01-01T00:00:00[UTC]")), Some(at("2028-02-29T00:00:00[UTC]")));
        assert!(zone("Paris").is_err());
    }

    #[test]
    fn missed_times_are_one_run_and_an_early_look_is_none() {
        let c = cron::parse("0 * * * *").unwrap();
        let z = TimeZone::UTC;
        let (a, b) = (at("2026-05-01T10:30:00[UTC]"), at("2026-05-04T09:15:00[UTC]"));
        assert_eq!(due(&c, &z, a, a + 60), None);
        assert_eq!(due(&c, &z, a, b), Some(at("2026-05-04T09:00:00[UTC]")));
        assert_eq!(due(&c, &z, b, b + 1), None);
        assert_eq!(due(&c, &z, at("2026-05-04T09:00:00[UTC]"), b), None, "what ran on the dot is not due again");
    }

    struct Project(PathBuf);
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn project(name: &str, all: &[Schedule]) -> Project {
        let d = std::env::temp_dir().join(format!("cove-schedule-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        write(&d, all).unwrap();
        Project(d)
    }
    fn sched(id: &str, command: &str) -> Schedule {
        Schedule { id: id.into(), name: id.into(), command: command.into(), when: "0 7 * * *".into(), zone: "UTC".into(), on: true, ..Default::default() }
    }

    #[test]
    fn a_run_is_recorded_with_its_exit_and_its_output() {
        std::env::set_var("COVE_TOKEN", "not-for-a-run");
        let p = project("runs", &[sched("ok", "echo hello; pwd; echo \"t=[$COVE_TOKEN]\""), sched("bad", "echo no >&2; exit 3")]);
        assert_eq!(run(&p.0, "ok", "you"), Ok(0));
        assert_eq!(run(&p.0, "bad", "schedule"), Ok(3));
        let d = dir_of(&p.0, "ok").unwrap();
        let r = &runs(&d)[0];
        assert!(r.good() && r.ended >= r.at && r.by == "you");
        let text = std::fs::read_to_string(d.join(format!("{}.log", r.at))).unwrap();
        assert!(text.contains("hello") && text.contains(&p.0.display().to_string()) && text.contains("t=[]"), "{text}");
        assert_eq!(runs(&dir_of(&p.0, "bad").unwrap())[0].exit, Some(3));
        assert!(run(&p.0, "gone", "you").is_err());
        assert!(dir_of(&p.0, "../x").is_err());
    }

    #[test]
    fn stop_ends_what_it_started_and_one_run_goes_at_a_time() {
        let p = project("stop", &[sched("long", "sleep 60 & echo $! > child; wait")]);
        let root = p.0.clone();
        let t = std::thread::spawn(move || run(&root, "long", "you"));
        let until = Instant::now() + Duration::from_secs(20);
        while std::fs::read_to_string(p.0.join("child")).unwrap_or_default().trim().is_empty() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(run(&p.0, "long", "you").unwrap_err().contains("already"));
        // Due meanwhile: said, not started.
        let d = dir_of(&p.0, "long").unwrap();
        put(&d.join("fired"), b"0").unwrap();
        one(&p.0, &sched("long", ""), now() + 5).unwrap();
        assert!(runs(&d)[0].note.contains("still going"));
        std::fs::write(d.join("stop"), "").unwrap();
        assert_ne!(t.join().unwrap(), Ok(0));
        assert!(runs(&d).iter().any(|r| r.note == "stopped"));
        let child: i32 = std::fs::read_to_string(p.0.join("child")).unwrap().trim().parse().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_ne!(unsafe { libc::kill(child, 0) }, 0, "its children end with it");
    }

    #[test]
    fn a_schedule_new_to_this_machine_waits_for_its_next_time() {
        let p = project("new", &[sched("a", "true")]);
        let d = dir_of(&p.0, "a").unwrap();
        one(&p.0, &sched("a", "true"), 1_800_000_000).unwrap();
        assert_eq!(fired(&d), Some(1_800_000_000));
        assert!(runs(&d).is_empty());
    }

    #[test]
    fn alerts_say_a_failure_and_the_first_success_after_it_and_no_output() {
        let s = sched("weekly", "x");
        let ok = ScheduleRun { exit: Some(0), ended: 1, ..Default::default() };
        let bad = ScheduleRun { exit: Some(2), ended: 1, ..Default::default() };
        let root = Path::new("/p/sales.example.org");
        assert_eq!(alert(root, &s, &ok, Some(&ok)), None);
        assert_eq!(alert(root, &s, &ok, None), None);
        assert_eq!(alert(root, &s, &ok, Some(&bad)).unwrap(), "weekly works again (sales.example.org).");
        assert_eq!(alert(root, &s, &bad, None).unwrap(), "weekly failed (sales.example.org): exit 2. Its output is in Cove: Jobs, Schedules.");
        assert_eq!(host_of("https://hooks.slack.com/services/T/B/secret"), "hooks.slack.com");
    }

    #[test]
    fn ids_are_names_and_never_shared() {
        let a = new_id("Weekly Sales, EU!", &[]);
        assert_eq!(a, "weekly-sales-eu");
        assert_eq!(new_id("weekly sales eu", &[sched(&a, "x")]), "weekly-sales-eu-1");
        assert_eq!(new_id("週報", &[]), "schedule");
    }
}
