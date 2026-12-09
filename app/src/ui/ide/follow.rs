//! Files and Editor follow the App (operator, 2026-12-09: "clicking around in
//! the App/Viewer actually updates the Files and Editor panels to be the
//! directory/file location as well as the file itself ... cove knows where we
//! are in the app"). The site's page says which of its files draws what was
//! clicked, with one message to the window that frames it:
//!
//!   parent.postMessage({ cove: "source", path: "src/r/apps/scatter.R", line: 12 }, "*")
//!
//! (the box starter's src/js/cove-source.js sends it for every element marked
//! data-cove-source). Cove takes it only from the App's own site, and only a
//! path inside the open project; the file opens in the Editor, at its line,
//! and Files goes to its folder.

/// What a site said: a file inside its project, and a line in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub origin: String,
    pub path: String,
    pub line: Option<usize>,
}

/// `path` as a file inside the project, or None: relative, no `..`, no
/// backslashes or control characters, not absurdly long.
pub fn inside(path: &str) -> Option<String> {
    let p = path.trim().trim_start_matches("./");
    let ok = !p.is_empty()
        && p.len() < 400
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.chars().any(char::is_control)
        && p.split('/').all(|s| !s.is_empty() && s != "..");
    ok.then(|| p.to_owned())
}

/// Whether a message from `origin` is the App's site for `host`: the site
/// itself, or Cove's own origin (a project shown through /port/<n>/).
pub fn from_site(origin: &str, host: &str, own: &str) -> bool {
    origin == format!("https://{host}") || origin == format!("http://{host}") || (!own.is_empty() && origin == own)
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::{Cell, RefCell};

    use wasm_bindgen::{closure::Closure, JsCast, JsValue};

    use super::Said;

    thread_local! {
        static HEARD: RefCell<Vec<Said>> = const { RefCell::new(Vec::new()) };
        static LISTENING: Cell<bool> = const { Cell::new(false) };
    }

    fn get(v: &JsValue, k: &str) -> JsValue {
        js_sys::Reflect::get(v, &JsValue::from_str(k)).unwrap_or(JsValue::UNDEFINED)
    }

    /// One listener for the page's life; what it hears waits for `take`.
    pub fn listen(ctx: &eframe::egui::Context) {
        if LISTENING.with(|l| l.replace(true)) {
            return;
        }
        let Some(w) = web_sys::window() else { return };
        let ctx = ctx.clone();
        let cb = Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| {
            let data = get(&e, "data");
            if get(&data, "cove").as_string().as_deref() != Some("source") {
                return;
            }
            let (Some(origin), Some(path)) = (get(&e, "origin").as_string(), get(&data, "path").as_string()) else { return };
            let line = get(&data, "line").as_f64().filter(|l| *l >= 1.0 && *l < 1e7).map(|l| l as usize);
            HEARD.with(|h| {
                let mut h = h.borrow_mut();
                h.push(Said { origin, path, line });
                if h.len() > 32 {
                    h.remove(0);
                }
            });
            ctx.request_repaint();
        });
        let _ = w.add_event_listener_with_callback("message", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    pub fn take() -> Vec<Said> {
        HEARD.with(|h| std::mem::take(&mut *h.borrow_mut()))
    }

    pub fn own_origin() -> String {
        web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default()
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{listen, own_origin, take};

/// The desktop app shows sites in its own webview, which sends nothing yet.
#[cfg(not(target_arch = "wasm32"))]
pub fn listen(_ctx: &eframe::egui::Context) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn take() -> Vec<Said> {
    Vec::new()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn own_origin() -> String {
    String::new()
}

impl super::Ide {
    /// What the App's site said since the last frame: the newest file it
    /// named, opened in the Editor at its line, and Files at its folder.
    pub(crate) fn follow_app(&mut self, ctx: &eframe::egui::Context) {
        listen(ctx);
        let heard = take();
        let Some(d) = self.domain.clone() else { return };
        let own = own_origin();
        let Some((path, line)) = heard.into_iter().rev().filter(|s| from_site(&s.origin, &d.host, &own)).find_map(|s| inside(&s.path).map(|p| (p, s.line))) else { return };
        let root = d.path.trim_end_matches('/');
        let full = format!("{root}/{path}");
        let dir = full.rsplit_once('/').map_or(root.to_owned(), |(d, _)| d.to_owned());
        self.list(&dir, ctx);
        self.open_file(&path, ctx);
        if let Some(l) = line {
            self.goto = Some((full, l));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{from_site, inside};

    #[test]
    fn only_a_path_inside_the_project() {
        assert_eq!(inside("src/r/apps/scatter.R").as_deref(), Some("src/r/apps/scatter.R"));
        assert_eq!(inside("./app.R").as_deref(), Some("app.R"));
        for bad in ["", "/etc/passwd", "../x", "src/../../x", "a//b", "a\\b", "a\nb"] {
            assert_eq!(inside(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_the_apps_own_site() {
        assert!(from_site("https://rxedn.drennanfreddy.ndexr.io", "rxedn.drennanfreddy.ndexr.io", "https://cove.ndexr.io"));
        assert!(from_site("https://cove.ndexr.io", "rxedn.drennanfreddy.ndexr.io", "https://cove.ndexr.io"));
        assert!(!from_site("https://evil.example", "rxedn.drennanfreddy.ndexr.io", "https://cove.ndexr.io"));
        assert!(!from_site("https://nasa.ndexr.io", "rxedn.drennanfreddy.ndexr.io", ""));
    }
}
