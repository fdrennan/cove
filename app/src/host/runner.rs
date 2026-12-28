//! The machine's commands: short, time-boxed probes (`capture`) and handing a
//! command to the person's own terminal (`open_in_terminal`). Each runs in a
//! login shell so an app launched from Finder, a desktop menu or an Open
//! OnDemand session sees the same PATH as a terminal (Homebrew, ~/.local/bin,
//! Lmod modules, ndexr). The kernels (kernel.rs) start through the same shell.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// What `signal_group` sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sig {
    Int,
    Term,
    Kill,
}

/// Signal the process group `pid` leads. By the system call, never the `kill`
/// program: Ubuntu 24.04's (procps 4.0.4) can read `kill -KILL -16303` as pid
/// -1, everything the person runs. A Cove that ended on a Mac's Linux machine
/// (2026-12-28) took the person's login and their other programs with it.
pub fn signal_group(pid: u32, sig: Sig) {
    #[cfg(unix)]
    if let Some(group) = group_of(pid) {
        let n = match sig {
            Sig::Int => libc::SIGINT,
            Sig::Term => libc::SIGTERM,
            Sig::Kill => libc::SIGKILL,
        };
        // SAFETY: a plain system call on a number checked above.
        unsafe { libc::kill(group, n) };
    }
    #[cfg(not(unix))]
    let _ = (pid, sig);
}

/// The target that means this one group. 0 would be Cove's own, 1 everything.
#[cfg(unix)]
fn group_of(pid: u32) -> Option<i32> {
    i32::try_from(pid).ok().filter(|p| *p > 1).map(|p| -p)
}

/// An ndexr CLI shipped beside this binary, if any: Contents/Resources/bin in
/// the macOS .app, <prefix>/lib/cove/bin in the Linux tarball, or the
/// same bin/ in an EasyBuild prefix. It goes on the END of PATH: a
/// user-installed ndexr wins, the bundled one is the fallback that makes a
/// fresh machine work out of the box.
pub fn bundled_bin_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let here = exe.parent()?.to_path_buf();
    let up = here.parent()?;
    // Never this binary itself: when ndexr.app's executable was named `ndexr`
    // and no CLI was bundled, Contents/MacOS matched, every `ndexr …` the app ran
    // launched another window, and neo opened ndexr in a loop (2026-10-11).
    let me = exe.canonicalize().ok();
    [up.join("Resources").join("bin"), up.join("lib").join("cove").join("bin"), here]
        .into_iter()
        .find(|d| {
            let cli = d.join("ndexr");
            cli.is_file() && cli.canonicalize().ok() != me
        })
}

pub use crate::api::shell_quote;

/// Set by `cove serve`: this process answers a browser, so nothing it
/// runs may prompt on this machine's screen (stack.rs's pkexec).
static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_serving() {
    SERVING.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn serving() -> bool {
    SERVING.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn login_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| Path::new(s).is_file())
        .unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() })
}

/// `cmd` for a login shell. The bundled CLI goes first: it ships with this
/// Cove, and the laptop's own /usr/local/bin/ndexr was 0.0.49 against the
/// bundle's 0.0.142 and won (2026-11-02). What the shell's /etc/profile drops
/// goes back at the end: NDEXR_SHELL_PATH, the PATH a cell (cell-entry.sh) or
/// code.ndexr.io started with, which its terminals restore the same way
/// (ndexr-shell.sh). Without it a cell's Cove server found no `ndexr` or
/// `claude` in /opt/ndexr/bin, and glimpse and the manifests said "the ndexr
/// CLI is not on this machine".
pub fn with_path(cmd: &str) -> String {
    let first = bundled_bin_dir().map(|d| format!("{}:", d.display())).unwrap_or_default();
    let last = std::env::var("NDEXR_SHELL_PATH").ok().filter(|p| !p.is_empty()).map(|p| format!(":{p}")).unwrap_or_default();
    if first.is_empty() && last.is_empty() {
        return cmd.to_owned();
    }
    format!("export PATH=\"{first}$PATH{last}\"; {cmd}")
}

/// Lmod's record of what is loaded, as inherited from whatever started this
/// process. In a cell, cell-entry.sh loads R (eb-R-env.sh) before it starts
/// `cove serve`; a kernel's login shell then resets PATH (/etc/profile)
/// but kept that record, so `ml env/r4.6_py3.13-release` skipped R as
/// "already loaded" and the R console said "no R here" while Python, never
/// loaded, came up (2026-10-13). Every shell that loads modules starts
/// without it; MODULEPATH and LMOD_CMD stay, so Lmod itself still works.
pub fn forget_loaded_modules(command: &mut Command) {
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy();
        if k == "LOADEDMODULES" || k == "_LMFILES_" || k.starts_with("_ModuleTable") || k.starts_with("__LMOD_REF_COUNT") || k.starts_with("__LMOD_STACK") {
            command.env_remove(k.as_ref());
        }
    }
}

/// Run `cmd` once in a login shell and return trimmed stdout (for probes).
/// Never longer than 20 s: a probe that waits on a network or a database
/// (`ndexr whoami` on a laptop with no postgres) must not hang the UI.
pub fn capture(cmd: &str) -> Option<String> {
    capture_within(cmd, Duration::from_secs(20))
}

/// `capture` with an explicit deadline; the whole process group is killed at it.
pub fn capture_within(cmd: &str, limit: Duration) -> Option<String> {
    run_within(cmd, &[], limit, false).filter(|(ok, s)| *ok && !s.is_empty()).map(|(_, s)| s)
}

/// What `cmd` printed, its errors included, whether or not it succeeded,
/// with `envs` set for it alone (a secret stays off the command line). None:
/// it could not start, or ran past `limit`.
pub fn output_within(cmd: &str, envs: &[(&str, &str)], limit: Duration) -> Option<String> {
    run_within(cmd, envs, limit, true).map(|(_, s)| s)
}

fn run_within(cmd: &str, envs: &[(&str, &str)], limit: Duration, errors: bool) -> Option<(bool, String)> {
    let mut command = Command::new(login_shell());
    forget_loaded_modules(&mut command);
    command
        .args(["-lc", &with_path(&if errors { format!("{{ {cmd}; }} 2>&1") } else { cmd.to_owned() })])
        .env("NO_COLOR", "1")
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            _ => {
                signal_group(child.id(), Sig::Kill);
                let _ = child.wait();
                return None;
            }
        }
    };
    let s = String::from_utf8_lossy(&reader.join().ok()?).trim().to_owned();
    Some((status.success(), s))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One group ends and a program beside it, the same person's, does not.
    #[cfg(unix)]
    #[test]
    fn ending_a_group_leaves_everything_else() {
        use std::os::unix::process::CommandExt;
        assert_eq!((group_of(0), group_of(1), group_of(u32::MAX), group_of(16303)), (None, None, None, Some(-16303)));
        let sleeper = || std::process::Command::new("sleep").arg("30").process_group(0).spawn().unwrap();
        let (mut ended, mut beside) = (sleeper(), sleeper());
        signal_group(ended.id(), Sig::Kill);
        assert!(!ended.wait().unwrap().success());
        assert!(beside.try_wait().unwrap().is_none(), "a program beside the group ended too");
        beside.kill().unwrap();
        beside.wait().unwrap();
    }

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }
}


/// `command` in `dir`, in a login shell as whoever runs this (the person, in
/// their session): its exit code, stdout and stderr, each cut at 200 KB, or
/// ended after `secs` (most 600). The MCP connector's run_command.
pub fn run_command(dir: &str, command: &str, secs: u64) -> Result<serde_json::Value, String> {
    if !std::path::Path::new(dir).is_dir() {
        return Err(format!("{dir}: no such folder"));
    }
    let mut c = Command::new(login_shell());
    forget_loaded_modules(&mut c);
    c.args(["-lc", &with_path(command)]).current_dir(dir).env("NO_COLOR", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| format!("could not start a shell: {e}"))?;
    let take = |r: Option<Box<dyn std::io::Read + Send>>| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = take(child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let err = take(child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 600));
    let (code, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(s)) => break (s.code(), false),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            _ => {
                signal_group(child.id(), Sig::Kill);
                let _ = child.wait();
                break (None, true);
            }
        }
    };
    let cut = |b: Vec<u8>| {
        let t = String::from_utf8_lossy(&b).into_owned();
        if t.len() > 200_000 {
            let mut at = t.len() - 200_000;
            while !t.is_char_boundary(at) {
                at += 1;
            }
            format!("[first {} bytes cut]\n{}", at, &t[at..])
        } else {
            t
        }
    };
    Ok(serde_json::json!({ "exit_code": code, "timed_out": timed_out, "stdout": cut(out.join().unwrap_or_default()), "stderr": cut(err.join().unwrap_or_default()) }))
}

#[cfg(test)]
mod run_command_tests {
    #[test]
    fn a_command_reports_its_code_output_and_timeout() {
        let d = std::env::temp_dir();
        let v = super::run_command(&d.display().to_string(), "echo out; echo err >&2; exit 3", 30).unwrap();
        assert_eq!((v["exit_code"].as_i64(), v["timed_out"].as_bool()), (Some(3), Some(false)), "{v}");
        assert_eq!(v["stdout"].as_str().unwrap().trim(), "out");
        assert_eq!(v["stderr"].as_str().unwrap().trim(), "err");
        let slow = super::run_command(&d.display().to_string(), "sleep 5", 1).unwrap();
        assert_eq!(slow["timed_out"], true);
        assert!(super::run_command("/no/such/dir", "true", 5).is_err());
    }
}
