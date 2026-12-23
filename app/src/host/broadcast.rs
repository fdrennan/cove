//! Recording the Cove window, and streaming it live to YouTube, Twitch or any
//! RTMP server (docs/broadcast.md; operator, 2026-12-17: "what about being able
//! to use the desktop app to record the screen or screencast"; 2026-12-22:
//! "focus on building into cove streaming and recording for youtube/twitch").
//!
//! The stack's FFmpeg grabs Cove's own X11 window - the panels and the App
//! panel's webview together, as the person sees them. Only this window: no
//! other app, no desktop, no portal dialog. Cove forces X11 on Linux (main.rs,
//! the webview needs it), so this works on an X11 session and on Wayland
//! through XWayland alike.
//!
//! A `Cast` is one encoder (encode.rs) and the sinks it feeds (fan.rs): a
//! recording is a cast with a file, a stream is one with places to send to,
//! and a stream that is also kept is both. Everything is held `DELAY` before it
//! leaves, so hiding the screen takes back what had just been on it.

pub mod encode;
pub mod fan;
pub mod keys;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use encode::Now;
use fan::{Make, Sink, State};

/// How long everything waits before it is sent or saved.
pub const DELAY: Duration = Duration::from_secs(4);
/// After a hide, how long the encoder may still hold frames from before it.
const SETTLE: Duration = Duration::from_millis(1500);

/// Where recordings go: ~/Videos/Cove.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join("Videos").join("Cove"))
}

/// What sound goes into a recording (the Record menu; saved per machine).
/// Both on by default: a screencast without sound was the first complaint
/// (operator, 2026-12-18: "make sure we are managing sound and getting sound").
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sound {
    /// The default microphone (PulseAudio's default source).
    pub mic: bool,
    /// What the computer plays - the App panel's site, a video, an alert -
    /// through the default output (that sink's monitor). All of it, not only
    /// Cove's: PulseAudio has no per-window capture to ask for.
    pub computer: bool,
}

impl Default for Sound {
    fn default() -> Sound {
        Sound { mic: true, computer: true }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rate {
    /// Whatever the picture needs: a file on this computer.
    Quality,
    /// This many kbit/s, always: what a live service asks for.
    Constant(u32),
}

/// What to cast.
#[derive(Clone)]
pub struct Plan {
    /// The X11 window: Cove's own, or the app's (desktop/play.rs).
    pub window: u64,
    /// The picture's size, fixed from start to end; the window is fitted in.
    pub canvas: (u32, u32),
    /// Pictures a second: 30 for Cove, 60 for an app that moves.
    pub fps: u32,
    pub rate: Rate,
    pub sound: Sound,
    /// Into ~/Videos/Cove.
    pub file: bool,
    pub to: Vec<Target>,
}

#[derive(Clone)]
pub struct Target {
    pub name: String,
    pub url: String,
    pub key: String,
}

/// A size as an encoder takes it: even both ways.
pub fn even(w: f32, h: f32) -> (u32, u32) {
    ((w.max(2.0) as u32) & !1, (h.max(2.0) as u32) & !1)
}

#[derive(Default)]
struct Shared {
    /// The running encoder's stdin.
    stdin: Mutex<Option<ChildStdin>>,
    now: Mutex<Now>,
    /// Take back this much of what is held (hide).
    cut: Mutex<Option<Duration>>,
    stop: Mutex<bool>,
    /// The encoder was asked to start again (the window changed size).
    again: Mutex<bool>,
    sound: Mutex<Option<String>>,
    sinks: Mutex<Vec<(String, Arc<Mutex<State>>)>>,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn tell(&self, text: &str) {
        if let Some(i) = self.stdin.lock().unwrap().as_mut() {
            let _ = i.write_all(text.as_bytes()).and_then(|()| i.flush());
        }
    }
}

pub struct Cast {
    shared: Arc<Shared>,
    pub path: Option<PathBuf>,
    pub started: Instant,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Cast {
    /// Everything slow - finding FFmpeg, the encoder, the sound - is on the
    /// cast's own thread, so the window never waits; what goes wrong there is
    /// `check`'s answer.
    pub fn start(plan: Plan) -> Result<Cast, String> {
        let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty()).ok_or("Recording needs an X display (DISPLAY is not set).")?;
        let path = if plan.file {
            let dir = dir().ok_or("HOME is not set.")?;
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            Some(dir.join(format!("cove-{}.mp4", local_stamp())))
        } else {
            None
        };
        let shared = Arc::new(Shared::default());
        let started = Instant::now();
        let (s, p) = (shared.clone(), path.clone());
        let thread = std::thread::spawn(move || {
            if let Err(e) = run(&s, &plan, &display, p, started) {
                *s.error.lock().unwrap() = Some(e);
            }
        });
        Ok(Cast { shared, path, started, thread: Some(thread) })
    }

    /// Err with FFmpeg's own words once it has ended on its own.
    pub fn check(&self) -> Result<(), String> {
        match self.shared.error.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// "mic + computer", "none (no microphone found)": what is going in.
    pub fn sound(&self) -> Option<String> {
        self.shared.sound.lock().unwrap().clone()
    }

    /// Each place it goes and how that is going.
    pub fn sinks(&self) -> Vec<(String, State)> {
        self.shared.sinks.lock().unwrap().iter().map(|(n, s)| (n.clone(), s.lock().unwrap().clone())).collect()
    }

    /// Cover the picture and silence every sound, or show it again. Hiding
    /// also takes back the last `back` of what has not left yet.
    pub fn hide(&self, on: bool, back: Duration) {
        let now = {
            let mut n = self.shared.now.lock().unwrap();
            if n.hidden == on {
                return;
            }
            n.hidden = on;
            *n
        };
        self.shared.tell(&now.commands());
        if on {
            *self.shared.cut.lock().unwrap() = Some(back);
        }
    }

    /// Whether the picture is covered, by hand or by itself.
    pub fn hidden(&self) -> bool {
        self.shared.now.lock().unwrap().hidden
    }

    pub fn mute(&self, on: bool) {
        let now = {
            let mut n = self.shared.now.lock().unwrap();
            n.muted = on;
            *n
        };
        self.shared.tell(&now.commands());
    }

    /// The window has a new size: grab it again.
    pub fn refit(&self) {
        *self.shared.again.lock().unwrap() = true;
        self.shared.tell("q");
    }

    fn end(&self) {
        *self.shared.stop.lock().unwrap() = true;
        self.shared.tell("q");
    }

    /// Finish: what is held still goes out, and the file is closed on the
    /// cast's own thread, so the window never stalls.
    pub fn stop(mut self) -> Option<PathBuf> {
        self.end();
        self.thread.take();
        self.path.clone()
    }

    /// 0:42, 12:05, 1:02:09.
    pub fn elapsed(&self) -> String {
        let s = self.started.elapsed().as_secs();
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }
}

/// Cove closing on a running cast: the file gets its ending before the
/// process goes.
impl Drop for Cast {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            self.end();
            let until = Instant::now() + Duration::from_secs(5);
            while !t.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// The file sink: a fragmented MP4 while it is written, so a crash leaves what
/// was recorded, made an ordinary one when it is closed.
fn to_file(path: &Path, ff: &str) -> Make {
    let (path, ff) = (path.to_owned(), ff.to_owned());
    Make {
        name: "Recording".into(),
        again: false,
        secret: String::new(),
        command: Box::new(move || {
            let mut c = Command::new(&ff);
            c.args(["-hide_banner", "-nostats", "-loglevel", "error", "-progress", "pipe:1", "-stats_period", "0.5", "-y"])
                .args(["-f", "mpegts", "-probesize", "2M", "-analyzeduration", "1000000", "-i", "pipe:0", "-map", "0:v", "-map", "0:a", "-c", "copy"])
                .args(["-movflags", "+hybrid_fragmented+frag_keyframe", "-flush_packets", "1"])
                .arg(&path);
            Ok((c, None))
        }),
    }
}

fn run(s: &Arc<Shared>, plan: &Plan, display: &str, path: Option<PathBuf>, started: Instant) -> Result<(), String> {
    let ff = encode::ffmpeg()?;
    let mut encoder = encode::encoder(&ff);
    let src = encode::sources(&ff, plan.sound);
    *s.sound.lock().unwrap() = Some(src.words.clone());
    let mut sinks = Vec::new();
    if let Some(p) = &path {
        sinks.push(Sink::start(to_file(p, &ff)));
    }
    for t in &plan.to {
        sinks.push(Sink::start(keys::sink(&t.name, &t.url, &t.key, &ff)?));
    }
    *s.sinks.lock().unwrap() = sinks.iter().map(|k| (k.name.clone(), k.state.clone())).collect();
    let (mut split, mut held) = (fan::Splitter::default(), fan::Held::new(DELAY));
    let mut short = 0;
    let ended = loop {
        if *s.stop.lock().unwrap() {
            break Ok(());
        }
        let begun = Instant::now();
        let now = *s.now.lock().unwrap();
        let mut child = match Command::new(&ff)
            .args(encode::args(plan, display, &src, encoder, now, started.elapsed().as_secs_f64()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => break Err(format!("FFmpeg: {e}")),
        };
        *s.stdin.lock().unwrap() = child.stdin.take();
        // Asked for between the start and now.
        let late = *s.now.lock().unwrap();
        if late != now {
            s.tell(&late.commands());
        }
        if *s.stop.lock().unwrap() {
            s.tell("q");
        }
        let said = child.stderr.take().map(|e| std::thread::spawn(move || last_words(e)));
        split.restart();
        let mut out = child.stdout.take();
        let mut nothing = true;
        let mut buf = vec![0u8; 64 * 1024];
        while let Some(n) = out.as_mut().and_then(|o| o.read(&mut buf).ok()).filter(|n| *n > 0) {
            nothing = false;
            let t = Instant::now();
            // Before what was just read goes in: it is from the same moment.
            if let Some(back) = s.cut.lock().unwrap().take() {
                held.cut(t, back, SETTLE);
            }
            for p in split.feed(&buf[..n]) {
                held.push(p, t);
            }
            for p in held.due(t) {
                sinks.iter_mut().for_each(|k| k.push(&p));
            }
        }
        *s.stdin.lock().unwrap() = None;
        fan::wait(&mut child, Duration::from_secs(5));
        let why = said.and_then(|t| t.join().ok()).unwrap_or_default();
        // A window being dragged to a new size ends the grab over and over;
        // an FFmpeg that cannot run at all ends the same way, for longer.
        let asked = std::mem::take(&mut *s.again.lock().unwrap());
        short = if asked || begun.elapsed() > Duration::from_secs(5) { 0 } else { short + 1 };
        if short >= 12 {
            break Err(format!("Stopped: {}", if why.is_empty() { "FFmpeg ended" } else { &why }));
        }
        // The card's encoder passed its test and cannot take this picture: its
        // memory is full, or another program has its last session. The
        // processor can.
        if nothing && short > 0 && encoder != encode::PROCESSOR {
            (encoder, short) = (encode::PROCESSOR, 0);
            continue;
        }
        if short > 0 {
            std::thread::sleep(Duration::from_millis(400));
        }
    };
    for p in held.rest() {
        sinks.iter_mut().for_each(|k| k.push(&p));
    }
    sinks.into_iter().for_each(Sink::finish);
    ended
}

/// The last thing FFmpeg said that is not its answer to a command.
fn last_words(e: impl Read) -> String {
    use std::io::BufRead;
    std::io::BufReader::new(e).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty() && !l.contains("Enter command:") && !l.contains("Command reply")).last().unwrap_or_default()
}

/// Now in local time, as a file name: 20261217-201530.
fn local_stamp() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`, which outlives the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        return now.to_string();
    }
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

#[cfg(test)]
mod tests;
