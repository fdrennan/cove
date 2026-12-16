//! Every starter's public demo, as apps.ndexr.io last measured it
//! (operator, 2026-12-16: "don't download a template. Take over a working
//! application" - and "a green live indicator should mean something").
//!
//! apps.ndexr.io runs each demo at `<name>.apps.ndexr.io`, checks it every six
//! hours (catalog/health.py: status, page title, revision, what it runs on)
//! and serves the answer at /registry.json with CORS open. The explorer reads
//! it once each time it opens. A starter is called live only when that check
//! said so in the last 26 hours; no answer is "Not verified", never "Live".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::ui::kit::theme;

const REGISTRY: &str = "https://apps.ndexr.io/registry.json";

/// A missing field and a `null` alike read as "": the registry writes null for
/// a demo with no address or no revision yet, and one null used to fail the
/// whole list, so every row said "Not verified" (measured 2026-12-16).
fn text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(<Option<String> as serde::Deserialize>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Health {
    #[serde(default, deserialize_with = "text")]
    pub checked: String,
    #[serde(default, deserialize_with = "text")]
    pub revision: String,
    #[serde(default)]
    pub runs_on: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Demo {
    #[serde(deserialize_with = "text")]
    pub starter: String,
    #[serde(default, deserialize_with = "text")]
    pub url: String,
    #[serde(default, deserialize_with = "text")]
    pub host: String,
    /// live / down / unverified / workspace / unavailable (server.js `registry`).
    #[serde(default, deserialize_with = "text")]
    pub state: String,
    #[serde(default)]
    pub health: Option<Health>,
}

#[derive(serde::Deserialize)]
struct Registry {
    starters: Vec<Demo>,
}

/// By starter id. `None` until the answer comes; `Err` when it did not.
pub type Demos = Arc<Mutex<Option<Result<HashMap<String, Demo>, String>>>>;

pub fn fetch(slot: &Demos, ctx: &egui::Context) {
    let slot = slot.clone();
    let ctx = ctx.clone();
    ehttp::fetch(ehttp::Request::get(REGISTRY), move |r| {
        let got = r
            .map_err(|e| e.to_string())
            .and_then(|r| if r.ok { Ok(r) } else { Err(format!("apps.ndexr.io answered {}", r.status)) })
            .and_then(|r| serde_json::from_slice::<Registry>(&r.bytes).map_err(|e| e.to_string()))
            .map(|reg| reg.starters.into_iter().map(|d| (d.starter.clone(), d)).collect());
        *slot.lock().unwrap() = Some(got);
        ctx.request_repaint();
    });
}

/// What the demo is, in words first: the mark is a shape as well as a colour,
/// so it reads without hue (the operator is colour blind).
pub fn status(demos: &Demos, starter: &str) -> (&'static str, &'static str, Color32) {
    let g = demos.lock().unwrap();
    let Some(Ok(all)) = g.as_ref() else { return ("?", "Not verified", theme::text()) };
    match all.get(starter).map(|d| d.state.as_str()) {
        Some("live") => ("●", "Live", theme::ok()),
        Some("down") => ("▲", "Down", theme::warn()),
        Some("workspace") => ("—", "No public demo", theme::text()),
        Some("unavailable") => ("✕", "Unavailable", theme::text()),
        _ => ("?", "Not verified", theme::text()),
    }
}

/// The demo to show, when it has a public address that was measured live.
pub fn live(demos: &Demos, starter: &str) -> Option<Demo> {
    let g = demos.lock().unwrap();
    g.as_ref()?.as_ref().ok()?.get(starter).filter(|d| d.state == "live" && !d.url.is_empty()).cloned()
}

/// How many of these starters have a live demo.
pub fn live_count<'a>(demos: &Demos, starters: impl Iterator<Item = &'a str>) -> usize {
    let g = demos.lock().unwrap();
    let Some(Ok(all)) = g.as_ref() else { return 0 };
    starters.filter(|s| all.get(*s).is_some_and(|d| d.state == "live")).count()
}

/// The demos let only *.ndexr.io pages frame them (their CSP
/// frame-ancestors), so a Cove served anywhere else - a self-run server, a
/// loopback - gets a tab per demo instead of a preview that stays white
/// (measured 2026-12-16 from 127.0.0.1: ERR_BLOCKED_BY_RESPONSE).
pub fn can_frame() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.location().hostname().ok()).is_some_and(|h| h == "ndexr.io" || h.ends_with(".ndexr.io"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// The status, as one line: "● Live".
pub fn badge(ui: &mut egui::Ui, demos: &Demos, starter: &str, size: f32) {
    let (mark, words, c) = status(demos, starter);
    ui.add(egui::Label::new(RichText::new(format!("{mark} {words}")).size(size).strong().color(c)).extend());
}

/// What the last check found: when, which revision, what serves it.
pub fn detail(d: &Demo) -> String {
    let h = d.health.clone().unwrap_or_default();
    // 2026-12-16T17:20:11+00:00 -> 2026-12-16 17:20 UTC
    let when = if h.checked.len() >= 16 { format!("checked {} {} UTC", &h.checked[..10], &h.checked[11..16]) } else { "not checked".to_owned() };
    let runs = match (h.runs_on.get("APP_LANGUAGE").and_then(|v| v.as_str()), h.runs_on.get("APP_KIND").and_then(|v| v.as_str())) {
        (Some(l), Some("module")) => format!("{l} module on the platform"),
        (Some(l), _) => format!("{l} app on its own port"),
        _ => String::new(),
    };
    [d.host.clone(), when, if h.revision.is_empty() { String::new() } else { format!("revision {}", h.revision) }, runs]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
