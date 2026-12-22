//! Where a stream goes: YouTube, Twitch, or any RTMP server, and the stream
//! key each one gave the person. Kept as the other keys are (secrets.rs): in
//! the person's own AWS Secrets Manager when they are signed in to AWS, else a
//! 0600 file in their home. A key reaches FFmpeg through a 0600 file deleted
//! once read, never its command line, which every process here can list.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::fan::Make;

/// Both services' own encrypted ingest (Twitch's from ingest.twitch.tv/ingests,
/// its "Default", which is the nearest; 2026-12-22).
pub const YOUTUBE: &str = "rtmps://a.rtmps.youtube.com:443/live2";
pub const TWITCH: &str = "rtmps://ingest.global-contribute.live-video.net:443/app";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub youtube: String,
    pub twitch: String,
    /// Any other server: rtmp:// or rtmps://host/app, and its key.
    pub server: String,
    pub server_key: String,
}

fn file() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".config/ndexr/stream-keys.json")
}

pub fn load() -> Keys {
    crate::host::secrets::kept("stream").or_else(|| serde_json::from_slice(&std::fs::read(file()).ok()?).ok()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// Keep them; says where.
pub fn save(k: &Keys) -> Result<String, String> {
    for v in [&k.youtube, &k.twitch, &k.server, &k.server_key] {
        if v.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("A stream key or address has no spaces in it: paste it again.".into());
        }
    }
    if !k.server.is_empty() {
        split(&k.server)?;
    }
    let v = serde_json::to_value(k).map_err(|e| e.to_string())?;
    if let Some(r) = crate::host::secrets::keep("stream", &v) {
        r?;
        let _ = std::fs::remove_file(file());
        return Ok("Kept in your AWS Secrets Manager.".into());
    }
    let f = file();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    private(&f, v.to_string().as_bytes())?;
    Ok("Kept on this computer, readable only by you.".into())
}

/// Write `f` anew, 0600 from its first byte.
fn private(f: &std::path::Path, text: &[u8]) -> Result<(), String> {
    let _ = std::fs::remove_file(f);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(f).and_then(|mut o| o.write_all(text)).map_err(|e| format!("{}: {e}", f.display()))
}

/// An RTMP address as FFmpeg is given it, the server and then the app.
fn split(url: &str) -> Result<(String, String), String> {
    let bad = || format!("{url} is not an RTMP address (rtmp://server/app or rtmps://server/app)");
    let (scheme, rest) = url.trim().split_once("://").filter(|(s, _)| matches!(*s, "rtmp" | "rtmps")).ok_or_else(bad)?;
    let (host, app) = rest.split_once('/').ok_or_else(bad)?;
    let app = app.trim_matches('/');
    if host.is_empty() || app.is_empty() {
        return Err(bad());
    }
    Ok((format!("{scheme}://{host}"), app.to_owned()))
}

/// The sink that sends to `url` with `key`.
pub fn sink(name: &str, url: &str, key: &str, ffmpeg: &str) -> Result<Make, String> {
    let (server, app) = split(url)?;
    let (key, ffmpeg, who) = (key.to_owned(), ffmpeg.to_owned(), name.to_owned());
    let secret = key.clone();
    let command = move || {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let f = dir.join(format!("cove-live-{}-{nanos}-{}", std::process::id(), who.len()));
        private(&f, format!("rtmp_app={app}\nrtmp_playpath={key}\n").as_bytes())?;
        let mut c = Command::new(&ffmpeg);
        c.args(["-hide_banner", "-nostats", "-loglevel", "error", "-progress", "pipe:1", "-stats_period", "0.5"])
            .args(["-f", "mpegts", "-probesize", "2M", "-analyzeduration", "1000000", "-i", "pipe:0"])
            .args(["-map", "0:v", "-map", "0:a", "-c", "copy", "-fpre:v"])
            .arg(&f)
            // A server that stops answering ends this FFmpeg, which is what
            // starts the next one.
            .args(["-rw_timeout", "10000000", "-flvflags", "no_duration_filesize", "-f", "flv"])
            .arg(format!("{server}/{app}"));
        Ok((c, Some(f)))
    };
    Ok(Make { name: name.to_owned(), command: Box::new(command), again: true, secret })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_in_no_argument() {
        let m = sink("Twitch", TWITCH, "live_1_abc", "ffmpeg").unwrap();
        let (cmd, f) = (m.command)().unwrap();
        let f = f.unwrap();
        assert!(cmd.get_args().all(|a| !a.to_string_lossy().contains("live_1_abc")));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "rtmp_app=app\nrtmp_playpath=live_1_abc\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn an_address_is_a_server_and_an_app() {
        assert_eq!(split(YOUTUBE).unwrap(), ("rtmps://a.rtmps.youtube.com:443".into(), "live2".into()));
        assert!(split("https://youtube.com/live").is_err());
        assert!(split("rtmp://host").is_err());
    }
}
