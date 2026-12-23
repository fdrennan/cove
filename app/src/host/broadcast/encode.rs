//! The encoder: one FFmpeg from the stack that grabs Cove's window and the
//! sound, and writes one MPEG transport stream to its stdout (fan.rs sends it
//! on). While it runs it takes commands on its stdin: hide the picture, mute.

use std::process::{Command, Stdio};
use std::sync::OnceLock;

use super::{Plan, Rate};

/// 8.0.3 carries x11grab, libx264, NVENC, PulseAudio and RTMPS (measured on
/// CernVM-FS 2026-12-22).
const MODULE: &str = "FFmpeg/8.0.3-GCCcore-13.3.0";

/// That FFmpeg's own path, found once: loading a module takes seconds, and
/// the stack's programs carry their library paths, so each start after the
/// first is immediate. `COVE_FFMPEG` names another.
pub fn ffmpeg() -> Result<String, String> {
    static FF: OnceLock<String> = OnceLock::new();
    if let Some(f) = FF.get() {
        return Ok(f.clone());
    }
    let f = match std::env::var("COVE_FFMPEG").ok().filter(|f| !f.is_empty()) {
        Some(f) => f,
        None => {
            let use_sh = crate::host::use_sh().ok_or("Recording and streaming use the ndexr stack's FFmpeg, and the stack is not on this machine (/opt/ndexr/stack).")?;
            // No `set -u`: Lmod's `ml` under it returned 0 and put nothing on
            // PATH (2026-12-18).
            let out = Command::new("bash")
                .args(["-c", r#". "$0" >/dev/null 2>&1; ml "$1" >/dev/null 2>&1; command -v ffmpeg"#])
                .arg(&use_sh)
                .arg(MODULE)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| format!("bash: {e}"))?;
            let f = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if f.is_empty() {
                return Err(format!("the stack has no {MODULE}"));
            }
            f
        }
    };
    Ok(FF.get_or_init(|| f).clone())
}

fn output(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).stdin(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

/// The processor's encoder, which every FFmpeg here has.
pub const PROCESSOR: &str = "libx264";

/// The graphics card's encoder where one works, else x264 on the processor.
/// Tried once by encoding a moment of nothing. `COVE_ENCODER` names one.
pub fn encoder(ff: &str) -> &'static str {
    static E: OnceLock<&'static str> = OnceLock::new();
    E.get_or_init(|| {
        let nvenc = match std::env::var("COVE_ENCODER").as_deref() {
            Ok("libx264") => false,
            Ok("h264_nvenc") => true,
            _ => Command::new(ff)
                .args(["-loglevel", "quiet", "-f", "lavfi", "-i", "nullsrc=s=640x360:d=0.1", "-c:v", "h264_nvenc", "-f", "null", "-"])
                .stdin(Stdio::null())
                .status()
                .is_ok_and(|s| s.success()),
        };
        if nvenc { "h264_nvenc" } else { "libx264" }
    })
}

/// The sound found for what was asked: PulseAudio source names, and in words
/// what is going in ("mic + computer", "none (no microphone found)").
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Sources {
    pub mic: Option<String>,
    pub computer: Option<String>,
    pub words: String,
}

/// Find them. A source that is not there is left out rather than failing the
/// recording. Where the default "microphone" is itself the output's monitor (a
/// desktop with no microphone), it is the computer's sound, not a second
/// source. `COVE_RECORD_SINK` names another output to record.
pub fn sources(ff: &str, ask: super::Sound) -> Sources {
    if !ask.mic && !ask.computer {
        return Sources { words: "none (sound off)".into(), ..Default::default() };
    }
    if !output(ff, &["-hide_banner", "-devices"]).contains(" pulse ") {
        return Sources { words: "none (this FFmpeg has no sound input)".into(), ..Default::default() };
    }
    if output("pactl", &["info"]).is_empty() {
        return Sources { words: "none (no sound server, PulseAudio or PipeWire, answered)".into(), ..Default::default() };
    }
    let sink = std::env::var("COVE_RECORD_SINK").unwrap_or_else(|_| output("pactl", &["get-default-sink"]));
    let mic = output("pactl", &["get-default-source"]);
    found(ask, &mic, &sink)
}

fn found(ask: super::Sound, mic: &str, sink: &str) -> Sources {
    let mic = (ask.mic && !mic.is_empty() && !mic.ends_with(".monitor")).then(|| mic.to_owned());
    let computer = (ask.computer && !sink.is_empty()).then(|| format!("{sink}.monitor"));
    let words = match (&mic, &computer) {
        (Some(_), Some(_)) => "mic + computer",
        (Some(_), None) => "mic",
        (None, Some(_)) if ask.mic => "computer, no microphone found",
        (None, Some(_)) => "computer",
        (None, None) if ask.mic => "none (no microphone found)",
        (None, None) => "none (nothing to play from)",
    };
    Sources { mic, computer, words: words.into() }
}

/// What the encoder starts as; the rest is told to it while it runs.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Now {
    pub hidden: bool,
    pub muted: bool,
}

impl Now {
    /// Lines for a running encoder's stdin. Hidden is the picture and every
    /// sound; muted is the microphone.
    pub fn commands(self) -> String {
        let on = |b: bool| u8::from(b);
        format!(
            "cdrawbox@hide -1 enable {}\ncvolume@mic -1 volume {}\ncvolume@computer -1 volume {}\n",
            on(self.hidden),
            on(!self.hidden && !self.muted),
            on(!self.hidden)
        )
    }
}

/// The encoder's arguments. `at` is where in the broadcast it starts: a
/// window that changes size needs a new grab, and its stream carries on from
/// the last one's time at the same picture size, so nothing downstream notices.
///
/// The processor's encoder is held to 30 pictures a second: it shares the
/// processor with the app it records.
pub fn args(plan: &Plan, display: &str, src: &Sources, encoder: &str, now: Now, at: f64) -> Vec<String> {
    let (w, h) = plan.canvas;
    let fps = if encoder == PROCESSOR { plan.fps.min(30) } else { plan.fps };
    let mut a: Vec<String> = Vec::new();
    let mut add = |s: &str| a.extend(s.split(' ').map(str::to_owned));
    add("-hide_banner -nostats -loglevel error");
    add(&format!("-f x11grab -thread_queue_size 512 -window_id {:#x} -framerate {} -draw_mouse 1 -i {display}", plan.window, fps));
    let vol = |on: bool| u8::from(on);
    let mut graph = format!(
        "[0:v]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,drawbox@hide=t=fill:color=0x14161c:enable={},format=yuv420p[v];",
        vol(now.hidden)
    );
    let mut named = Vec::new();
    for (name, source, on) in [("mic", &src.mic, !now.hidden && !now.muted), ("computer", &src.computer, !now.hidden)] {
        if let Some(s) = source {
            // -isync 0: on the picture's clock. FFmpeg starts each input at
            // its own zero, and the sound opens later: it ran 0.3 to 1.3 s
            // ahead of the picture (measured 2026-12-22, a flash and a beep).
            add("-f pulse -thread_queue_size 1024 -isync 0 -i");
            add(s);
            named.push(name);
            graph += &format!("[{}:a]volume@{name}={},aresample=48000:async=1[{name}];", named.len(), vol(on));
        }
    }
    // Always a sound track: YouTube expects one, and a recording has the same
    // shape with sound off.
    match named[..] {
        [] => {
            add("-re -f lavfi -i anullsrc=r=48000:cl=stereo");
            graph += "[1:a]anull[a]";
        }
        [one] => graph += &format!("[{one}]anull[a]"),
        _ => graph += "[mic][computer]amix=inputs=2:duration=longest:normalize=0[a]",
    }
    add("-filter_complex");
    add(&graph);
    add(&format!("-map [v] -map [a] -r {} -g {}", fps, fps * 2));
    add(&format!("-c:v {encoder}"));
    match (encoder, plan.rate) {
        ("h264_nvenc", Rate::Quality) => add("-preset p4 -rc vbr -cq 23 -b:v 0 -no-scenecut 1 -forced-idr 1"),
        ("h264_nvenc", Rate::Constant(k)) => add(&format!("-preset p4 -rc cbr -b:v {k}k -maxrate {k}k -bufsize {}k -no-scenecut 1 -forced-idr 1", k * 2)),
        // Threads that share one picture, not one each: nothing is held back,
        // and on a busy computer it is two to three times as fast (2026-12-23,
        // 1600x900 at load 70: 0.51-0.79x real time against 0.22x).
        (_, Rate::Quality) => add("-preset veryfast -tune zerolatency -threads 6 -crf 21 -sc_threshold 0"),
        (_, Rate::Constant(k)) => add(&format!("-preset veryfast -b:v {k}k -minrate {k}k -maxrate {k}k -bufsize {}k -sc_threshold 0 -x264-params nal-hrd=cbr", k * 2)),
    }
    add("-c:a aac -b:a 160k -ar 48000 -ac 2 -flush_packets 1 -muxdelay 0");
    add(&format!("-output_ts_offset {at:.3} -f mpegts pipe:1"));
    a
}

#[cfg(test)]
mod tests {
    use super::super::Sound;
    use super::*;

    #[test]
    fn asked_for_is_not_got() {
        let both = Sound { mic: true, computer: true };
        assert_eq!(found(both, "mic0", "out").words, "mic + computer");
        let s = found(both, "out.monitor", "out");
        assert_eq!((s.mic, s.words.as_str()), (None, "computer, no microphone found"));
        assert_eq!(found(Sound { mic: true, computer: false }, "", "out").words, "none (no microphone found)");
    }

    #[test]
    fn a_game_is_recorded_at_sixty_only_by_the_card() {
        let plan = Plan { window: 1, canvas: (1280, 720), fps: 60, rate: Rate::Quality, sound: Sound { mic: false, computer: false }, file: true, to: vec![] };
        let rate = |enc: &str| args(&plan, ":9", &found(plan.sound, "", ""), enc, Now::default(), 0.0).join(" ");
        assert!(rate("h264_nvenc").contains("-framerate 60") && rate("h264_nvenc").contains("-r 60 -g 120"));
        assert!(rate(PROCESSOR).contains("-framerate 30") && rate(PROCESSOR).contains("-r 30 -g 60"));
    }

    #[test]
    fn hiding_covers_the_picture_and_every_sound() {
        let c = Now { hidden: true, muted: false }.commands();
        assert_eq!(c, "cdrawbox@hide -1 enable 1\ncvolume@mic -1 volume 0\ncvolume@computer -1 volume 0\n");
        assert!(Now { hidden: false, muted: true }.commands().contains("volume@mic -1 volume 0"));
    }

    #[test]
    fn every_sound_is_on_the_pictures_clock() {
        let plan = Plan { window: 1, canvas: (1280, 720), fps: 30, rate: Rate::Quality, sound: Sound { mic: true, computer: true }, file: true, to: vec![] };
        let a = args(&plan, ":9", &found(plan.sound, "m", "o"), "libx264", Now::default(), 0.0);
        let pulse = a.iter().filter(|x| *x == "pulse").count();
        assert_eq!((pulse, a.windows(2).filter(|w| w[0] == "-isync" && w[1] == "0").count()), (2, 2), "{a:?}");
    }

    #[test]
    fn there_is_always_a_sound_track() {
        let plan = Plan { window: 1, canvas: (1280, 720), fps: 30, rate: Rate::Constant(3000), sound: Sound::default(), file: false, to: vec![] };
        for s in [Sources::default(), found(Sound::default(), "m", "o"), found(Sound::default(), "", "o")] {
            let a = args(&plan, ":9", &s, "libx264", Now::default(), 0.0);
            assert!(a.iter().any(|x| x.ends_with("[a]")), "{a:?}");
            assert!(a.iter().all(|x| !x.is_empty()));
        }
    }
}
