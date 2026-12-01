//! The learning event bridge, `ndexr.learn/1` (learn.ndexr.io BRIDGE.md,
//! referral #935). learn.ndexr.io embeds the learner's own Cove and teaches in
//! it; Cove draws on one canvas, so Learn can neither find a button nor hear a
//! click. Cove tells it two things over postMessage: where named controls are
//! (anchors) and what meaningful thing happened (events).
//!
//! The page holds the wire (web/index.html `window.coveLearn`): it answers
//! only the window that framed Cove, only from an https://*.ndexr.io origin,
//! nothing before that parent's `hello`, and posts back to that exact origin.
//! This side decides what is said, once per frame (`end_frame`).
//!
//! Anchors are the walkthroughs' marks (tour.rs `mark`): one registry of where
//! things are drawn, with `ANCHORS` naming the ones Learn may ask for. Events
//! are said where they happen (`event`), or read off the frame (a project, a
//! tab or Help coming up). Only the open project's: never another's, and never
//! keystrokes, file contents, terminal text, agent messages or credentials.
//! A path is allowed, its contents never.
//!
//! The desktop app has no parent page: everything here is a no-op there.

use eframe::egui;

/// Each anchor id Learn may watch (BRIDGE.md "Anchor ids"; renaming one breaks
/// Learn's lessons), and the mark it is drawn as. `ready` lists exactly these.
/// Not marked: `status.new` (no such control in the status bar).
const ANCHORS: [(&str, &str); 40] = [
    ("mode.workspace", "mode:Ide"),
    ("mode.sites", "mode:Connect"),
    ("mode.builds", "mode:Builds"),
    ("mode.atlas", "mode:Atlas"),
    ("mode.account", "mode:Account"),
    ("projects.new", "project-button"),
    ("projects.create", "projects.create"),
    ("catalogue.create", "catalogue.create"),
    ("tab.agents", "tab:Agents"),
    ("tab.console", "tab:Console"),
    ("tab.files", "tab:Files"),
    ("tab.app", "tab:App"),
    ("tab.logs", "tab:Logs"),
    ("tab.environment", "tab:Environment"),
    ("tab.install", "tab:Install"),
    ("tab.settings", "tab:Account"),
    ("tab.terminal", "tab:Terminal"),
    ("editor", "editor"),
    ("app.start", "app:up"),
    ("app.restart", "app:restart"),
    ("app.stop", "app:down"),
    ("app.build", "app:build"),
    ("app.open", "app.open"),
    ("logs.errors_only", "logs.errors_only"),
    ("agent.mode.ask", "agent.mode.ask"),
    ("agent.mode.plan", "agent.mode.plan"),
    ("agent.mode.auto", "agent.mode.auto"),
    ("agent.input", "agent.input"),
    ("status.save", "status.save"),
    ("status.thread", "status.thread"),
    ("status.versions", "status.versions"),
    ("status.help", "help-button"),
    ("help.show_me_how", "help.show_me_how"),
    ("versions.restore", "versions.restore"),
    ("settings.visibility.publish", "settings.visibility.publish"),
    ("settings.access", "settings.access"),
    ("settings.access.login", "settings.access.login"),
    ("settings.record", "settings.record"),
    ("menu.main", "cove-menu"),
    ("menu.project.convert", "menu.project.convert"),
];

/// The tabs whose coming to the front is `tab.opened`, as the IDE draws their
/// panes (app.rs `pane:{tab:?}`), and the word Learn is told.
const TABS: [(&str, &str); 11] = [
    ("pane:Agents", "agents"),
    ("pane:Console", "console"),
    ("pane:Terminal", "terminal"),
    ("pane:Files", "files"),
    ("pane:App", "app"),
    ("pane:Logs", "logs"),
    ("pane:Environment", "environment"),
    ("pane:Install", "install"),
    ("pane:Plots", "plots"),
    ("pane:Viewer", "viewer"),
    ("pane:Account", "settings"),
];

/// At most ten anchor reports a second (BRIDGE.md).
const ANCHOR_EVERY: f64 = 0.1;

#[derive(Default)]
struct Bridge {
    /// `hello` came and no `bye` since: Learn is listening.
    on: bool,
    watch: Vec<&'static str>,
    /// The last anchors sent, as sent, and when.
    sent: String,
    sent_at: f64,
    /// The open project: events about any other are never sent.
    project: String,
    help: bool,
    fronts: Vec<&'static str>,
    outbox: Vec<serde_json::Value>,
}

thread_local! {
    static BRIDGE: std::cell::RefCell<Bridge> = std::cell::RefCell::new(Bridge::default());
}

/// A project Learn asked to have made (`create`, BRIDGE.md): its host and
/// starter. Cove offers it in its own Projects flow; the person confirms.
pub struct Ask {
    pub host: String,
    pub starter: String,
}

/// Something meaningful happened in `project` (BRIDGE.md "Event names").
/// `detail` and `path` are "" when there is none; `path` is relative to the
/// project. Said only while Learn listens, and only about the open project
/// (a project just created becomes it).
pub fn event(name: &str, project: &str, detail: &str, path: &str) {
    BRIDGE.with(|b| push(&mut b.borrow_mut(), name, project, detail, path));
}

fn push(b: &mut Bridge, name: &str, project: &str, detail: &str, path: &str) {
    if name == "project.created" {
        b.project = project.to_owned();
    }
    if !b.on || project.is_empty() || project != b.project {
        return;
    }
    let mut m = serde_json::json!({ "type": "event", "name": name, "project": project, "at": now_iso() });
    if !detail.is_empty() {
        m["detail"] = detail.chars().take(120).collect::<String>().into();
    }
    if !path.is_empty() {
        m["path"] = path.trim_start_matches('/').into();
    }
    b.outbox.push(m);
}

/// Once per frame, after everything is drawn (app.rs): read what Learn sent,
/// say what changed, report the watched anchors. `project` is the open one,
/// `help` whether Help is open, `ide` whether the IDE's panes are on screen
/// (another mode hides them without closing any). Returns Learn's asks to
/// create a project.
pub fn end_frame(ctx: &egui::Context, project: Option<&str>, help: bool, ide: bool) -> Vec<Ask> {
    let mut asks = Vec::new();
    if !page::framed() {
        return asks;
    }
    // Learn's messages wait in the page until a frame reads them: a frame at
    // least four times a second while framed, so a `hello` is answered at once.
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let now = ctx.input(|i| i.time);
    let open = project.unwrap_or("").to_owned();
    let fronts_now = fronts(ctx);
    BRIDGE.with(|b| {
        let b = &mut *b.borrow_mut();
        while let Some(raw) = page::take() {
            let Ok(m) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
            match m["type"].as_str().unwrap_or("") {
                "hello" => {
                    // What is already open is where Learn starts, not news.
                    *b = Bridge { on: true, project: open.clone(), help, fronts: fronts_now.clone(), ..Bridge::default() };
                    let ids: Vec<&str> = ANCHORS.iter().map(|(id, _)| *id).collect();
                    page::post(&serde_json::json!({ "type": "ready", "version": env!("CARGO_PKG_VERSION"), "anchors": ids }));
                }
                "watch" => {
                    let want: Vec<String> = m["anchors"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
                    b.watch = ANCHORS.iter().map(|(id, _)| *id).filter(|id| want.iter().any(|w| w == id)).take(20).collect();
                    b.sent.clear();
                    b.sent_at = f64::NEG_INFINITY;
                }
                "bye" => *b = Bridge::default(),
                "create" => {
                    let host = m["host"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                    let starter = m["starter"].as_str().unwrap_or("").trim().to_owned();
                    if b.on && plausible_host(&host) {
                        asks.push(Ask { host, starter });
                    }
                }
                _ => {}
            }
        }
        if !b.on {
            return;
        }
        // Read off the frame: the project, Help, a tab come to the front.
        if open != b.project {
            b.project = open.clone();
            push(b, "project.opened", &open, "", "");
        }
        if help && !b.help {
            push(b, "help.opened", &open, "", "");
        }
        b.help = help;
        if ide {
            for t in &fronts_now {
                if !b.fronts.contains(t) {
                    let word = TABS.iter().find(|(m, _)| m == t).map_or("", |(_, w)| *w);
                    push(b, "tab.opened", &open, word, "");
                }
            }
            b.fronts = fronts_now;
        }
        if !b.watch.is_empty() && now - b.sent_at >= ANCHOR_EVERY {
            // Points to CSS pixels of the canvas: egui's zoom; the page adds
            // where the canvas sits in the frame.
            let z = ctx.zoom_factor();
            let screen = ctx.content_rect();
            let mut rects = serde_json::Map::new();
            for id in &b.watch {
                let mark = ANCHORS.iter().find(|(a, _)| a == id).map_or(*id, |(_, m)| *m);
                let r = crate::ui::tour::marked(ctx, mark).filter(|r| r.is_positive() && screen.intersects(*r));
                rects.insert((*id).to_owned(), match r {
                    Some(r) => serde_json::json!({ "x": (r.min.x * z).round(), "y": (r.min.y * z).round(), "w": (r.width() * z).round(), "h": (r.height() * z).round() }),
                    None => serde_json::Value::Null,
                });
            }
            let text = serde_json::Value::Object(rects.clone()).to_string();
            if text != b.sent {
                b.sent = text;
                b.sent_at = now;
                b.outbox.push(serde_json::json!({ "type": "anchors", "rects": rects }));
            }
        }
        for m in std::mem::take(&mut b.outbox) {
            page::post(&m);
        }
    });
    asks
}

/// The tab panes drawn this frame.
fn fronts(ctx: &egui::Context) -> Vec<&'static str> {
    TABS.iter().map(|(m, _)| *m).filter(|m| crate::ui::tour::marked(ctx, m).is_some()).collect()
}

/// A host name's shape; whether Cove would offer it is the IDE's question
/// (ide.rs new_domain_offers).
fn plausible_host(h: &str) -> bool {
    !h.is_empty() && h.len() < 254 && h.contains('.') && !h.contains("..") && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// The project a link asks for: `?new=<host>&starter=<id>` (referral #936),
/// which Learn reloads its frame to. None without one.
pub fn url_ask() -> Option<Ask> {
    #[cfg(target_arch = "wasm32")]
    {
        let p = web_sys::window().and_then(|w| w.location().search().ok()).and_then(|s| web_sys::UrlSearchParams::new_with_str(&s).ok())?;
        let host = p.get("new")?.trim().to_ascii_lowercase();
        return plausible_host(&host).then(|| Ask { host, starter: p.get("starter").unwrap_or_default().trim().to_owned() });
    }
    #[cfg(not(target_arch = "wasm32"))]
    None
}

fn now_iso() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let s: String = js_sys::Date::new_0().to_iso_string().into();
        // Whole seconds, as BRIDGE.md writes them.
        return format!("{}Z", s.split('.').next().unwrap_or(&s));
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

/// The page's half (web/index.html `window.coveLearn`).
mod page {
    #[cfg(target_arch = "wasm32")]
    fn call(name: &str, arg: Option<&str>) -> Option<wasm_bindgen::JsValue> {
        use wasm_bindgen::JsCast;
        let w = web_sys::window()?;
        let m = js_sys::Reflect::get(&w, &"coveLearn".into()).ok().filter(|m| !m.is_undefined() && !m.is_null())?;
        let f: js_sys::Function = js_sys::Reflect::get(&m, &name.into()).ok()?.dyn_into().ok()?;
        match arg {
            Some(a) => f.call1(&m, &wasm_bindgen::JsValue::from_str(a)).ok(),
            None => f.call0(&m).ok(),
        }
    }

    /// Cove is in another page's frame.
    pub fn framed() -> bool {
        #[cfg(target_arch = "wasm32")]
        return call("framed", None).and_then(|v| v.as_bool()).unwrap_or(false);
        #[cfg(not(target_arch = "wasm32"))]
        false
    }

    /// The next message Learn sent, as the page kept it.
    pub fn take() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        return call("take", None)?.as_string();
        #[cfg(not(target_arch = "wasm32"))]
        None
    }

    pub fn post(m: &serde_json::Value) {
        #[cfg(target_arch = "wasm32")]
        let _ = call("post", Some(&m.to_string()));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = m;
    }
}
