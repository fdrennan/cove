//! Models on a model server the deployment names (operator, 2026-12-04: run
//! open models such as Qwen in a Cove thread, "dont want to rely on
//! claude/anthropic for all agent communication"; and "anything inside of
//! cove ... is able to work on any system things deploy to").
//!
//! The server is whatever speaks the OpenAI API at an address the deployment
//! gives: llama.cpp's llama-server, vLLM, Ollama, LM Studio. Cove names none
//! of them and no model: it lists what the server says it has (`/v1/models`)
//! and offers each as `local:<id>` in the agent's model picker. A turn on one
//! runs OpenCode (opencode.rs), the open-source coding agent, against that
//! server. Where no address is set, the picker shows no such group.
//!
//! The address, highest first:
//!   1. the person's own setting (Settings.models_url)
//!   2. COVE_MODELS_URL, set for the whole server (/etc/cove/*.env) or the
//!      desktop app's environment
//! Given as a base URL (`http://127.0.0.1:8090`); a trailing `/v1` is allowed.
//! COVE_MODELS_KEY, if set, goes with every request as the bearer key.
//! COVE_MODELS_DEFAULT, if set, names the model listed first, which a new
//! thread with no model chosen starts on.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The picker's prefix for a model on the deployment's model server.
pub const PREFIX: &str = "local:";

pub fn is_local(model: &str) -> bool {
    model.starts_with(PREFIX)
}

/// The server's own name for a picked model.
pub fn id(model: &str) -> &str {
    model.strip_prefix(PREFIX).unwrap_or(model)
}

/// The model server's base URL, without a trailing `/v1` or `/`.
pub fn url() -> Option<String> {
    let set = crate::host::saved_settings().models_url;
    let raw = Some(set).filter(|s| !s.trim().is_empty()).or_else(|| std::env::var("COVE_MODELS_URL").ok())?;
    base(&raw)
}

fn base(raw: &str) -> Option<String> {
    let u = raw.trim().trim_end_matches('/');
    let u = u.strip_suffix("/v1").unwrap_or(u);
    (u.starts_with("http://") || u.starts_with("https://")).then(|| u.to_owned())
}

/// The bearer key the server wants, if it wants one.
pub fn key() -> Option<String> {
    std::env::var("COVE_MODELS_KEY").ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty())
}

/// The models a server lists, and why it is paused when it is.
type Listed = (Vec<String>, Option<String>);

/// What the server lists, asked at most every 10 s: the picker asks every
/// frame it is open, and a server that is down must not stall the UI.
static CACHE: Mutex<Option<(Instant, String, Result<Listed, String>)>> = Mutex::new(None);

pub fn view() -> crate::api::LocalModelsView {
    let Some(url) = url() else {
        return crate::api::LocalModelsView::default();
    };
    let mut c = CACHE.lock().unwrap();
    let fresh = c.as_ref().filter(|(at, u, _)| *u == url && at.elapsed() < Duration::from_secs(10)).map(|(_, _, r)| r.clone());
    let listed = fresh.unwrap_or_else(|| {
        let r = list(&url);
        *c = Some((Instant::now(), url.clone(), r.clone()));
        r
    });
    match listed {
        Ok((models, paused)) => crate::api::LocalModelsView { url, models, error: None, paused },
        Err(e) => crate::api::LocalModelsView { url, models: Vec::new(), error: Some(e), paused: None },
    }
}

/// Why no turn can start on the model server, asked of it now: it is paused.
pub fn paused() -> Option<String> {
    paused_in(&models(&url()?).ok()?)
}

/// A PAUSED SERVER SAYS SO ITSELF (operator, 2026-12-30: pause the graphics
/// card for a game, and Cove "needs to show disabled when that is the case").
/// Whoever takes the card answers on the server's port in its place, 503 with
/// `{"error":{"type":"paused","message":<why>},"data":[<its models>]}`. So
/// there is no flag file to go stale: the server's return ends the pause.
fn paused_in(v: &serde_json::Value) -> Option<String> {
    (v["error"]["type"] == "paused").then(|| v["error"]["message"].as_str().unwrap_or("the model server is paused").to_owned())
}

/// `GET <url>/v1/models`: the OpenAI shape, `{"data":[{"id":..}]}`. A
/// llama-server router also lists models it has not loaded yet, each loaded
/// on its first request.
fn list(url: &str) -> Result<Listed, String> {
    let v = models(url)?;
    let ids: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(str::to_owned)).collect();
    Ok((ordered(ids, std::env::var("COVE_MODELS_DEFAULT").ok().as_deref()), paused_in(&v)))
}

/// The context the server gives `id`, in tokens, where it says: a
/// llama-server router lists each model's `--ctx-size`, vLLM its
/// `max_model_len`. Without it OpenCode did not know the window, never
/// compacted, and sent turns past it: "request (66633 tokens) exceeds the
/// available context size (65536)", 7 times in 48 h (2026-12-19).
pub fn context(url: &str, id: &str) -> Option<u64> {
    let v = models(url).ok()?;
    let m = v["data"].as_array()?.iter().find(|m| m["id"] == id)?;
    window(m)
}

fn window(m: &serde_json::Value) -> Option<u64> {
    let args: Vec<&str> = m["status"]["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
    let flag = args.windows(2).find(|w| matches!(w[0], "--ctx-size" | "-c")).and_then(|w| w[1].parse().ok());
    flag.or_else(|| m["max_model_len"].as_u64()).filter(|n| *n > 0)
}

fn models(url: &str) -> Result<serde_json::Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).http_status_as_error(false).build().into();
    let mut req = agent.get(format!("{url}/v1/models"));
    if let Some(k) = key() {
        req = req.header("Authorization", format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|e| format!("the model server at {url} did not answer: {e}"))?;
    let status = resp.status();
    let body = resp.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| format!("the model server at {url} sent no model list: {e}"));
    if !status.is_success() {
        let said = body.ok().and_then(|b| serde_json::from_str(&b).ok()).filter(|v| paused_in(v).is_some());
        return said.ok_or_else(|| format!("the model server at {url} answered {status}"));
    }
    serde_json::from_str(&body?).map_err(|e| format!("the model server at {url} sent no model list: {e}"))
}

/// The server's models, the deployment's best first. A new thread with no
/// model chosen starts on the first (ui/agent.rs default_model), and in
/// alphabetical order that was gemma-4-e4b, a 4B model, ahead of
/// qwen3.5-9b (2026-12-08). COVE_MODELS_DEFAULT names the one to lead,
/// set beside COVE_MODELS_URL; the rest stay in name order.
fn ordered(mut ids: Vec<String>, lead: Option<&str>) -> Vec<String> {
    ids.sort();
    ids.dedup();
    if let Some(i) = lead.map(str::trim).and_then(|l| ids.iter().position(|id| id == l)) {
        let first = ids.remove(i);
        ids.insert(0, first);
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deployment_names_the_model_that_leads() {
        let ids = || vec!["qwen3.5-9b".to_owned(), "gemma-4-e4b".to_owned(), "qwen3.5-9b".to_owned()];
        assert_eq!(ordered(ids(), None), ["gemma-4-e4b", "qwen3.5-9b"]);
        assert_eq!(ordered(ids(), Some("qwen3.5-9b")), ["qwen3.5-9b", "gemma-4-e4b"]);
        assert_eq!(ordered(ids(), Some("not-here")), ["gemma-4-e4b", "qwen3.5-9b"], "a name the server lacks changes nothing");
    }

    #[test]
    fn window_is_the_served_context_not_the_trained_one() {
        // A llama-server router entry, as listed 2026-12-19: context_length is
        // what the model was trained on; --ctx-size is what it was given.
        let router = serde_json::json!({"id":"qwen","context_length":131072,"status":{"args":["llama-server","--alias","qwen","--ctx-size","65536","--parallel","1"]}});
        assert_eq!(window(&router), Some(65536));
        assert_eq!(window(&serde_json::json!({"id":"m","max_model_len":32768})), Some(32768));
        assert_eq!(window(&serde_json::json!({"id":"m"})), None);
    }

    #[test]
    fn a_paused_server_lists_its_models_and_says_why() {
        use std::io::{Read, Write};
        let answer = |status: &str, body: &str| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", l.local_addr().unwrap());
            let r = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                let _ = s.write_all(r.as_bytes());
            });
            list(&url)
        };
        let (ids, why) = answer("503 Service Unavailable", r#"{"error":{"type":"paused","message":"a game has the card"},"data":[{"id":"qwen"}]}"#).unwrap();
        assert_eq!((ids, why.as_deref()), (vec!["qwen".to_owned()], Some("a game has the card")));
        assert!(answer("503 Service Unavailable", r#"{"error":{"type":"unavailable_error","message":"Loading model"}}"#).is_err(), "busy or broken is not paused");
        assert_eq!(answer("200 OK", r#"{"data":[{"id":"qwen"}]}"#).unwrap(), (vec!["qwen".to_owned()], None));
    }

    #[test]
    fn base_takes_either_form() {
        assert_eq!(base("http://127.0.0.1:8090/v1/").as_deref(), Some("http://127.0.0.1:8090"));
        assert_eq!(base(" https://models.example.org ").as_deref(), Some("https://models.example.org"));
        assert_eq!(base("models.example.org"), None);
    }

    #[test]
    fn picker_prefix_round_trips() {
        assert!(is_local("local:qwen"));
        assert_eq!(id("local:qwen"), "qwen");
        assert!(!is_local("gpt-5.5"));
    }
}
