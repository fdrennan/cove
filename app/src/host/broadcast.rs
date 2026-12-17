//! Recording the Cove window (docs/broadcast.md, phase 1; operator,
//! 2026-12-17: "what about being able to use the desktop app to record the
//! screen or screencast").
//!
//! The stack's FFmpeg grabs Cove's own X11 window - the panels and the App
//! panel's webview together, as the person sees them - and writes an H.264
//! MP4 into ~/Videos/Cove. Only this window: no other app, no desktop, no
//! portal dialog. Cove forces X11 on Linux (main.rs, the webview needs it), so
//! this works on an X11 session and on Wayland through XWayland alike.
//!
//! The MP4 is fragmented: if Cove or FFmpeg dies mid-recording, what was
//! written up to then still plays.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The FFmpeg the recording runs on: 8.0.3 carries x11grab and libx264
/// (verified on CVMFS revision 126).
const FFMPEG: &str = "FFmpeg/8.0.3-GCCcore-13.3.0";

pub struct Recording {
    child: Child,
    pub path: PathBuf,
    log: PathBuf,
    pub started: Instant,
}

/// Where recordings go: ~/Videos/Cove.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join("Videos").join("Cove"))
}

/// Start recording X11 window `window` (Cove's own).
pub fn start(window: u64) -> Result<Recording, String> {
    let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty()).ok_or("Recording needs an X display (DISPLAY is not set).")?;
    let use_sh = crate::host::use_sh().ok_or("Recording uses the ndexr stack's FFmpeg, and the stack is not on this machine (/opt/ndexr/stack).")?;
    let dir = dir().ok_or("HOME is not set.")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("cove-{}.mp4", local_stamp()));
    let log = std::env::temp_dir().join(format!("cove-record-{}.log", std::process::id()));
    let err = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    // Even dimensions for yuv420p: a window 1281 px wide is cropped by one.
    let script = format!(
        ". {use_sh} >/dev/null 2>&1 && ml {FFMPEG} >/dev/null 2>&1 || {{ echo 'the stack has no {FFMPEG}' >&2; exit 127; }}\n\
         exec ffmpeg -hide_banner -nostats -loglevel error -y \
         -f x11grab -window_id {window:#x} -framerate 30 -draw_mouse 1 -i \"$1\" \
         -vf 'crop=trunc(iw/2)*2:trunc(ih/2)*2' \
         -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p -g 60 \
         -movflags +frag_keyframe+empty_moov+default_base_moof \"$2\"",
        use_sh = use_sh.display()
    );
    let child = Command::new("bash")
        .arg("-c")
        .arg(script)
        .arg("cove-record")
        .arg(&display)
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(err)
        .spawn()
        .map_err(|e| format!("bash: {e}"))?;
    Ok(Recording { child, path, log, started: Instant::now() })
}

impl Recording {
    /// Err with FFmpeg's own words once it has exited on its own.
    pub fn check(&mut self) -> Result<(), String> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(st)) => Err(format!("Recording stopped ({st}): {}", self.why())),
            Err(e) => Err(format!("Recording: {e}")),
        }
    }

    fn why(&self) -> String {
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output").trim().to_string();
        last
    }

    /// Ask FFmpeg to finish ('q' on its stdin) and wait for it on another
    /// thread, so the window never stalls; killed if it has not ended in 10 s.
    /// The file plays either way (fragmented MP4).
    pub fn stop(mut self) -> PathBuf {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        let path = self.path.clone();
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    let _ = std::fs::remove_file(&self.log);
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.log);
        });
        path
    }

    /// 0:42, 12:05, 1:02:09.
    pub fn elapsed(&self) -> String {
        let s = self.started.elapsed().as_secs();
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }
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
mod tests {
    #[test]
    fn a_stamp_is_a_file_name() {
        let s = super::local_stamp();
        assert_eq!(s.len(), 15, "{s}");
        assert!(s.chars().all(|c| c.is_ascii_digit() || c == '-'));
    }
}
