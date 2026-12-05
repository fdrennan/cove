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

/// What the server lists, asked at most every 30 s: the picker asks every
/// frame it is open, and a server that is down must not stall the UI.
static CACHE: Mutex<Option<(Instant, String, Result<Vec<String>, String>)>> = Mutex::new(None);

pub fn view() -> crate::api::LocalModelsView {
    let Some(url) = url() else {
        return crate::api::LocalModelsView::default();
    };
    let mut c = CACHE.lock().unwrap();
    let fresh = c.as_ref().filter(|(at, u, _)| *u == url && at.elapsed() < Duration::from_secs(30)).map(|(_, _, r)| r.clone());
    let listed = fresh.unwrap_or_else(|| {
        let r = list(&url);
        *c = Some((Instant::now(), url.clone(), r.clone()));
        r
    });
    match listed {
        Ok(models) => crate::api::LocalModelsView { url, models, error: None },
        Err(e) => crate::api::LocalModelsView { url, models: Vec::new(), error: Some(e) },
    }
}

/// `GET <url>/v1/models`: the OpenAI shape, `{"data":[{"id":..}]}`. A
/// llama-server router also lists models it has not loaded yet, each loaded
/// on its first request.
fn list(url: &str) -> Result<Vec<String>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).http_status_as_error(false).build().into();
    let mut req = agent.get(format!("{url}/v1/models"));
    if let Some(k) = key() {
        req = req.header("Authorization", format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|e| format!("the model server at {url} did not answer: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("the model server at {url} answered {}", resp.status()));
    }
    let body = resp.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| format!("the model server at {url} sent no model list: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("the model server at {url} sent no model list: {e}"))?;
    let mut ids: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(str::to_owned)).collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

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
