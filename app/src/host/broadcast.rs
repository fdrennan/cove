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
    /// What the script said it records (its first line), once it has said.
    sound: Option<String>,
}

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

/// Start recording X11 window `window` (Cove's own), with the sound asked for.
///
/// The script finds the sound sources itself and says on its first line what
/// it found (`sound: mic + computer`, `sound: none (...)`), which `sound()`
/// reads: asked-for is not got, and the bar shows what is being recorded. A
/// source that is not there is left out rather than failing the recording -
/// no microphone, or an FFmpeg built before the stack's had sound input
/// (FFmpeg 8.0.3 gained --enable-libpulse 2026-12-18). Where the default
/// "microphone" is itself the output's monitor (a desktop with no microphone),
/// it is the computer's sound, not a second source. `COVE_RECORD_SINK` names
/// another output to record (a virtual sink); `COVE_FFMPEG` another ffmpeg.
pub fn start(window: u64, sound: Sound) -> Result<Recording, String> {
    let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty()).ok_or("Recording needs an X display (DISPLAY is not set).")?;
    let use_sh = crate::host::use_sh().ok_or("Recording uses the ndexr stack's FFmpeg, and the stack is not on this machine (/opt/ndexr/stack).")?;
    let dir = dir().ok_or("HOME is not set.")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("cove-{}.mp4", local_stamp()));
    let log = std::env::temp_dir().join(format!("cove-record-{}.log", std::process::id()));
    let err = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let child = Command::new("bash")
        .arg("-c")
        .arg(SCRIPT)
        .arg("cove-record")
        .arg(&display)
        .arg(&path)
        .arg(format!("{window:#x}"))
        .env("COVE_REC_USE", &use_sh)
        .env("COVE_REC_FFMPEG_MODULE", FFMPEG)
        .env("COVE_REC_MIC", if sound.mic { "1" } else { "0" })
        .env("COVE_REC_COMPUTER", if sound.computer { "1" } else { "0" })
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(err)
        .spawn()
        .map_err(|e| format!("bash: {e}"))?;
    Ok(Recording { child, path, log, started: Instant::now(), sound: None })
}

/// The recording, as one bash script: $1 the display, $2 the file, $3 the
/// window. Video alone, or with one sound source, or two mixed (amix with
/// normalize=0, so neither is halved). Every input timestamps by the wall
/// clock, so sound and picture line up. No `set -u`: Lmod's `ml` under it
/// returned 0 and put nothing on PATH (2026-12-18). Even dimensions for yuv420p: a window
/// 1281 px wide is cropped by one.
const SCRIPT: &str = r#"set +u
. "$COVE_REC_USE" >/dev/null 2>&1
ml "$COVE_REC_FFMPEG_MODULE" >/dev/null 2>&1
ff="${COVE_FFMPEG:-ffmpeg}"
command -v "$ff" >/dev/null || { echo "the stack has no $COVE_REC_FFMPEG_MODULE" >&2; exit 127; }
src=(); said=()
if [ "$COVE_REC_MIC$COVE_REC_COMPUTER" = 00 ]; then
  why="sound off"
elif ! "$ff" -hide_banner -devices 2>/dev/null | grep -q ' pulse '; then
  why="this FFmpeg has no sound input; the stack's gets it with its next build"
elif ! command -v pactl >/dev/null || ! pactl info >/dev/null 2>&1; then
  why="no sound server (PulseAudio or PipeWire) answered"
else
  sink="${COVE_RECORD_SINK:-$(pactl get-default-sink 2>/dev/null)}"
  mic="$(pactl get-default-source 2>/dev/null)"
  case "$mic" in *.monitor) mic="";; esac
  if [ "$COVE_REC_MIC" = 1 ] && [ -n "$mic" ]; then src+=("$mic"); said+=(mic); fi
  if [ "$COVE_REC_COMPUTER" = 1 ] && [ -n "$sink" ]; then src+=("$sink.monitor"); said+=(computer); fi
  why="no microphone found"
  [ "$COVE_REC_MIC" = 1 ] || why="nothing to play from"
fi
args=(-f x11grab -thread_queue_size 512 -window_id "$3" -framerate 30 -draw_mouse 1 -i "$1")
for s in "${src[@]}"; do args+=(-f pulse -thread_queue_size 1024 -i "$s"); done
case ${#src[@]} in
  0) out=(-map 0:v); echo "sound: none ($why)" >&2 ;;
  1) out=(-map 0:v -map 1:a -c:a aac -b:a 160k); echo "sound: ${said[0]}" >&2 ;;
  *) out=(-filter_complex "[1:a][2:a]amix=inputs=2:duration=longest:normalize=0[a]" -map 0:v -map "[a]" -c:a aac -b:a 160k)
     echo "sound: ${said[0]} + ${said[1]}" >&2 ;;
esac
exec "$ff" -hide_banner -nostats -loglevel error -y "${args[@]}" "${out[@]}"   -vf 'crop=trunc(iw/2)*2:trunc(ih/2)*2' -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p -g 60   -movflags +frag_keyframe+empty_moov+default_base_moof "$2"
"#;

impl Recording {
    /// Err with FFmpeg's own words once it has exited on its own.
    pub fn check(&mut self) -> Result<(), String> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(st)) => Err(format!("Recording stopped ({st}): {}", self.why())),
            Err(e) => Err(format!("Recording: {e}")),
        }
    }

    /// "mic + computer", "computer", "none (no microphone found)" - what
    /// is going into the file, from the script's own first line.
    pub fn sound(&mut self) -> Option<&str> {
        if self.sound.is_none() {
            let text = std::fs::read_to_string(&self.log).unwrap_or_default();
            self.sound = text.lines().find_map(|l| l.strip_prefix("sound: ")).map(str::to_owned);
        }
        self.sound.as_deref()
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
