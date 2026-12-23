//! What Anthropic, OpenAI and Amazon Bedrock offer now, read from their own
//! lists so a model is in the picker the day it comes out
//! (project/models.rs). Anthropic's and OpenAI's are read with the platform's
//! keys, by the server; a key never leaves it, only the names. Bedrock's are
//! read on the person's own AWS sign-in.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::api::OfferedModels;

/// A list that was read is good for an hour; one that was not is asked for
/// again after five minutes.
const GOOD: Duration = Duration::from_secs(3600);
const AGAIN: Duration = Duration::from_secs(300);

type Kept = Mutex<Option<(Instant, Vec<String>)>>;

/// Read through `keep`. The last good list stays when a later read fails.
fn kept(keep: &Kept, read: impl FnOnce() -> Option<Vec<String>>) -> Vec<String> {
    let mut k = keep.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((until, v)) = &*k {
        if Instant::now() < *until {
            return v.clone();
        }
    }
    let got = read().filter(|v| !v.is_empty());
    let until = Instant::now() + if got.is_some() { GOOD } else { AGAIN };
    let v = got.or_else(|| k.take().map(|(_, v)| v)).unwrap_or_default();
    *k = Some((until, v.clone()));
    v
}

/// `{"data":[{"id":..}]}`, the shape both give.
fn ids(url: &str, headers: &[(&str, String)]) -> Option<Vec<String>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let mut req = agent.get(url);
    for (k, v) in headers {
        req = req.header(*k, v.as_str());
    }
    let body = req.call().ok()?.body_mut().with_config().limit(4 << 20).read_to_string().ok()?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    Some(v["data"].as_array()?.iter().filter_map(|m| m["id"].as_str().map(str::to_owned)).collect())
}

/// The platform's own variable, else this process's.
fn var(name: &str) -> Option<String> {
    super::registrar::platform_env(name).or_else(|| std::env::var(name).ok()).filter(|v| !v.is_empty())
}

/// Anthropic's models, and OpenAI's that the platform's proxy carries: only
/// those can run a turn. Without a key here the error is the one that makes a
/// signed-in desktop ask the platform (backend.rs PLATFORM_ONLY).
pub fn view() -> Result<OfferedModels, String> {
    static ANTHROPIC: Kept = Mutex::new(None);
    static OPENAI: Kept = Mutex::new(None);
    let key = var("ANTHROPIC_API_KEY").ok_or("the model lists are read with the platform's keys: no platform checkout on this machine")?;
    let anthropic = kept(&ANTHROPIC, || ids("https://api.anthropic.com/v1/models?limit=100", &[("x-api-key", key), ("anthropic-version", "2023-06-01".into())]));
    let openai = kept(&OPENAI, || {
        let k = var("LITELLM_MASTER_KEY")?;
        let mut v = ids("http://127.0.0.1:4000/v1/models", &[("Authorization", format!("Bearer {k}"))])?;
        // gpt-4o is routed for other parts of the platform, not the agent.
        v.retain(|m| m.starts_with("gpt-") && !m.starts_with("gpt-4"));
        v.sort_by(|a, b| b.cmp(a));
        Some(v)
    });
    Ok(OfferedModels { anthropic, openai, bedrock: Vec::new() })
}

/// The inference profiles the person's AWS account can call. Empty when they
/// have not signed in to AWS.
pub fn bedrock() -> OfferedModels {
    static BEDROCK: Kept = Mutex::new(None);
    OfferedModels { bedrock: kept(&BEDROCK, super::secrets::inference_profiles), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_that_fails_keeps_the_last_good_list() {
        let past = Instant::now();
        let k: Kept = Mutex::new(Some((past, vec!["a".into()])));
        assert_eq!(kept(&k, || None), ["a"]);
        assert_eq!(kept(&k, || panic!("asked again within five minutes")), ["a"]);
    }

    /// Against the real lists, with the platform's own keys. Run by hand.
    #[test]
    #[ignore]
    fn the_providers_answer() {
        let v = view().unwrap();
        println!("{v:?}");
        assert!(v.anthropic.iter().any(|m| m == "claude-opus-5-6") && v.anthropic.iter().any(|m| m == "claude-opus-5-5"));
        assert!(!v.openai.is_empty());
    }
}
