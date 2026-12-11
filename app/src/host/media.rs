//! `cove media ask <file> "<question>"`: a recording heard and watched as it
//! is, not as a transcript plus stills (operator, 2026-12-11, GPT-6.3 Astra's
//! launch: "we need to be able to do this"). Any agent can run it, Claude
//! included, so every model in Cove can reason over timing, tone, background
//! sound and movement in a recording the person drops in.
//!
//! OpenAI's Responses API with `gpt-6.3-astra`, the one model that takes
//! both (developers.openai.com guides, read 2026-12-11):
//!   - audio: an `input_audio` item naming an uploaded file (wav, mp3, m4a,
//!     webm, ogg; up to 20 minutes and 100 MiB a file);
//!   - video: the `video_read` tool run by OpenAI (`execution: server`) over
//!     an `input_video_reference` to the uploaded file; the model picks the
//!     stretches to look at again at a higher frame rate, or to hear again.
//! Files go up with purpose `user_data` and are deleted after the answer.
//!
//! The key is the person's: OPENAI_API_KEY in the environment (a run gets it
//! from their vault, secrets.rs env_for), else the one pasted into Connect
//! OpenAI (~/.config/ndexr/openai-key), else the platform's (host.rs
//! openai_key, readable only where the platform's .env is).

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

pub const MODEL: &str = "gpt-6.3-astra";
const MAX_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum Kind {
    Audio,
    Video,
}

/// What a file is, by its extension; None for anything else.
pub fn kind(path: &str) -> Option<Kind> {
    let ext = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "wav" | "mp3" | "m4a" | "ogg" | "oga" | "opus" | "flac" | "aac" => Some(Kind::Audio),
        "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => Some(Kind::Video),
        _ => None,
    }
}

/// The request body for one question about one uploaded file.
pub fn body(kind: &Kind, file_id: &str, question: &str) -> Value {
    let ask = json!({ "type": "input_text", "text": question });
    match kind {
        Kind::Audio => json!({
            "model": MODEL,
            "input": [{ "role": "user", "content": [{ "type": "input_audio", "file_id": file_id }, ask] }],
        }),
        Kind::Video => json!({
            "model": MODEL,
            "tools": [{ "type": "video_read", "execution": "server" }],
            "input": [{ "role": "user", "content": [{ "type": "input_video_reference", "execution": "server", "file_id": file_id }, ask] }],
        }),
    }
}

/// The answer's text: every `output_text` of every message, in order.
pub fn answer(v: &Value) -> String {
    if let Some(t) = v["output_text"].as_str().filter(|t| !t.is_empty()) {
        return t.to_owned();
    }
    let mut out = Vec::new();
    for item in v["output"].as_array().into_iter().flatten().filter(|i| i["type"] == "message") {
        for c in item["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "output_text") {
            if let Some(t) = c["text"].as_str() {
                out.push(t.to_owned());
            }
        }
    }
    out.join("\n\n")
}

fn key() -> Option<String> {
    std::env::var("OPENAI_API_KEY")
        .ok()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .or_else(crate::host::localagent::codex::saved_key)
        .or_else(crate::host::openai_key)
}

/// curl with the key on its stdin (`-H @-`), never in its arguments, so `ps`
/// never shows it.
fn curl(key: &str, args: &[&str], secs: u64) -> Result<Value, String> {
    use std::io::Write;
    let mut child = Command::new("curl")
        .args(["-sS", "--max-time", &secs.to_string(), "-H", "@-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    child.stdin.take().ok_or("curl: no stdin")?.write_all(format!("Authorization: Bearer {key}\n").as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| format!("OpenAI answered: {}", String::from_utf8_lossy(&out.stdout).chars().take(300).collect::<String>()))?;
    if let Some(e) = v["error"]["message"].as_str() {
        return Err(format!("OpenAI: {e}"));
    }
    Ok(v)
}

/// Ask `question` about the recording at `path`; the model's answer.
pub fn ask(path: &str, question: &str) -> Result<String, String> {
    let kind = kind(path).ok_or_else(|| format!("{path}: not a recording Cove can send (audio: wav mp3 m4a ogg flac; video: mp4 mov webm mkv)"))?;
    let size = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?.len();
    if size > MAX_BYTES {
        return Err(format!("{path} is {} MiB; OpenAI takes up to 100 MiB a file - cut it shorter first (ml FFmpeg; ffmpeg -ss … -t …)", size / 1024 / 1024));
    }
    let key = key().ok_or("no OpenAI key: connect OpenAI in Cove (AI providers), or set OPENAI_API_KEY")?;
    let up = curl(&key, &["https://api.openai.com/v1/files", "-F", "purpose=user_data", "-F", &format!("file=@{path}")], 600)?;
    let id = up["id"].as_str().ok_or("OpenAI kept no file id")?.to_owned();
    let req = serde_json::to_string(&body(&kind, &id, question)).map_err(|e| e.to_string())?;
    let r = curl(&key, &["https://api.openai.com/v1/responses", "-H", "Content-Type: application/json", "--data-binary", &req], 900);
    // The upload is not kept: one question, then gone.
    let _ = curl(&key, &["-X", "DELETE", &format!("https://api.openai.com/v1/files/{id}")], 30);
    let text = answer(&r?);
    if text.trim().is_empty() {
        return Err("the model gave no answer".into());
    }
    Ok(text)
}

/// `cove media ask <file> "<question>"`.
pub fn cli(args: &[String]) -> i32 {
    let usage = "usage: cove media ask <audio or video file> \"<question>\"\n\
                 Sends the recording to OpenAI's GPT-6.3 Astra, which hears and watches it as it is \
                 (timing, tone, background sound, movement), and prints the answer.";
    match args {
        [verb, file, q @ ..] if verb == "ask" && !q.is_empty() => match ask(file, &q.join(" ")) {
            Ok(t) => {
                println!("{t}");
                0
            }
            Err(e) => {
                eprintln!("cove media: {e}");
                1
            }
        },
        _ => {
            eprintln!("{usage}");
            2
        }
    }
}

/// How an agent is told to run it: this binary's own path, so it works where
/// `cove` is not on PATH.
pub fn command() -> String {
    std::env::current_exe().ok().map(|p| p.display().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| "cove".into()) + " media ask"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_are_told_apart_by_extension() {
        assert_eq!(kind("supporting_docs/call.M4A"), Some(Kind::Audio));
        assert_eq!(kind("a/b/demo.mov"), Some(Kind::Video));
        assert_eq!(kind("notes.md"), None);
        assert_eq!(kind("noext"), None);
    }

    #[test]
    fn audio_is_an_input_and_video_goes_through_video_read() {
        let a = body(&Kind::Audio, "file-1", "what is said?");
        assert_eq!(a["input"][0]["content"][0], json!({ "type": "input_audio", "file_id": "file-1" }));
        assert!(a.get("tools").is_none());
        let v = body(&Kind::Video, "file-2", "does the sound line up?");
        assert_eq!(v["tools"][0]["type"], "video_read");
        assert_eq!(v["input"][0]["content"][0]["type"], "input_video_reference");
        assert_eq!(v["input"][0]["content"][1]["text"], "does the sound line up?");
        assert_eq!(v["model"], MODEL);
    }

    #[test]
    fn the_answer_is_every_output_text() {
        let v = json!({ "output": [
            { "type": "video_read_call" },
            { "type": "message", "content": [{ "type": "output_text", "text": "At 0:04 the clap" }, { "type": "output_text", "text": "lands late." }] },
        ] });
        assert_eq!(answer(&v), "At 0:04 the clap\n\nlands late.");
        assert_eq!(answer(&json!({ "output_text": "short" })), "short");
    }
}
