//! The desktop app's embedded browser: the App panel shows a domain's live
//! site inside the IDE window, never in another app (operator, 2026-10-14:
//! "both need to render through their ide not open up the external webpage").
//!
//! A native webview - WKWebView on macOS, WebKitGTK 4.1 on Linux - laid over
//! the panel's rectangle, the way the browser build lays an iframe there
//! (ide.rs site_frame). It is a top-level page, not a frame, so X-Frame-Options
//! and a site password's form do not stand in its way. Every webview shares
//! one context whose cookies are kept on disk (`CONTEXT`), so the ndexr
//! sign-in happens once, for every panel and every launch.
//!
//! Per frame: the App panel (and the Viewer, `place_in`) asks for a rectangle,
//! and after the frame `end_frame` creates, moves, reloads or hides each
//! panel's own webview - so the site and a rendered page can be side by side. Linux needs
//! GTK running on this thread and its loop advanced (`turn`, from the window's
//! event loop, desktop/turn.rs), and only on X11 (wry's child webview).

use std::cell::RefCell;

use eframe::egui;

#[cfg_attr(not(feature = "webview"), allow(dead_code))]
struct Want {
    rect: egui::Rect,
    zoom: f32,
    url: String,
    seq: u64,
}

thread_local! {
    /// What each panel asked for this frame, by the panel's name.
    static WANT: RefCell<Vec<(&'static str, Want)>> = const { RefCell::new(Vec::new()) };
    /// F11 was pressed over a page since `take_f11` last looked.
    static F11: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether F11 was pressed over a page: the app's to answer, once.
pub fn take_f11() -> bool {
    F11.take()
}

#[cfg(all(feature = "webview", any(target_os = "macos", target_os = "linux")))]
mod imp {
    use std::cell::RefCell;

    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::{Rect, WebContext, WebView, WebViewBuilder};

    pub struct Shown {
        pub view: WebView,
        pub url: String,
        pub seq: u64,
        pub visible: bool,
        pub at: (egui::Rect, f32),
    }

    thread_local! {
        pub static VIEW: RefCell<Vec<(&'static str, Shown)>> = const { RefCell::new(Vec::new()) };
        /// Could not be made here (Wayland, no WebKitGTK): fall back for good.
        pub static BROKEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// One context for every webview, its cookies kept on disk. wry
        /// gives a webview built without one a context of its own, and
        /// WebKitGTK keeps that context's cookies in memory only: each App
        /// or Viewer webview Cove made started signed out, so every reload
        /// was the console.ndexr.io sign-in again (operator, 2026-11-03: "I
        /// keep having to sign in through ndexr-console in the gui in local
        /// cove every time it refreshes"). WKWebView keeps its own on disk.
        static CONTEXT: RefCell<Option<WebContext>> = const { RefCell::new(None) };
    }

    /// $XDG_DATA_HOME/cove/webview, else ~/.local/share/cove/webview.
    fn data_dir() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))?;
        let dir = base.join("cove/webview");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    pub fn supported() -> bool {
        if BROKEN.with(|b| b.get()) {
            return false;
        }
        // wry's child webview is X11-only on Linux.
        !cfg!(target_os = "linux") || std::env::var_os("WAYLAND_DISPLAY").is_none() || std::env::var_os("DISPLAY").is_some()
    }

    pub fn bounds(rect: egui::Rect, zoom: f32) -> Rect {
        Rect {
            position: LogicalPosition::new((rect.left() * zoom) as f64, (rect.top() * zoom) as f64).into(),
            size: LogicalSize::new((rect.width() * zoom).max(1.0) as f64, (rect.height() * zoom).max(1.0) as f64).into(),
        }
    }

    use eframe::egui;

    #[cfg(target_os = "linux")]
    fn gtk_ready() -> bool {
        thread_local! { static INIT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
        INIT.with(|i| {
            if i.get().is_none() {
                i.set(Some(gtk::init().is_ok()));
            }
            i.get() == Some(true)
        })
    }

    pub fn build(frame: &eframe::Frame, url: &str, b: Rect) -> Option<WebView> {
        #[cfg(target_os = "linux")]
        if !gtk_ready() {
            return None;
        }
        // Marked, so a Cove opened in it knows it is not the main one
        // (release.rs `embedded`: no update bar of its own).
        CONTEXT.with_borrow_mut(|c| {
            let ctx = c.get_or_insert_with(|| WebContext::new(data_dir()));
            match WebViewBuilder::new_with_web_context(ctx).with_url(url).with_initialization_script("window.__coveEmbedded = true;").with_bounds(b).build_as_child(frame) {
                Ok(v) => {
                    #[cfg(target_os = "linux")]
                    hear_f11(&v);
                    Some(v)
                }
                Err(e) => {
                    eprintln!("webview: {e}");
                    None
                }
            }
        })
    }

    /// X11 hands a key to the child window under the pointer, so with the
    /// mouse over a page F11 went to WebKit and Cove never saw it: no way into
    /// full screen, or out (operator, 2026-12-23). Heard on the page's own GTK
    /// window, before the page.
    #[cfg(target_os = "linux")]
    fn hear_f11(v: &WebView) {
        use gtk::prelude::*;
        use wry::WebViewExtUnix;
        let Some(top) = v.webview().toplevel() else { return };
        top.connect_key_press_event(|_, e| {
            if e.keyval() != gtk::gdk::keys::constants::F11 {
                return gtk::glib::Propagation::Proceed;
            }
            super::F11.set(true);
            gtk::glib::Propagation::Stop
        });
    }

    /// Linux: WebKitGTK paints and takes input through GTK's loop. Only once
    /// a webview has started GTK: before that, every frame panicked with "GTK
    /// has not been initialized" (the laptop, 2026-11-02, once WebKitGTK was
    /// installed and the binary could load).
    ///
    /// At most `PUMP_BUDGET` a frame: a live page (Shiny's websocket, an
    /// animation, a Cove inside the panel) can keep GTK's queue from ever
    /// emptying, and draining it to the end never let the frame finish -
    /// "Cove is not responding" on the laptop, opening svbt.ndexr.io
    /// (operator's screenshot, 2026-12-21). What is left goes next frame,
    /// 16 ms later (`turn`).
    pub fn pump() {
        #[cfg(target_os = "linux")]
        if gtk::is_initialized_main_thread() {
            super::drain(gtk::events_pending, || {
                gtk::main_iteration_do(false);
            }, super::PUMP_BUDGET);
        }
    }
}

/// How long one frame may spend turning GTK's loop.
#[cfg_attr(not(all(feature = "webview", target_os = "linux")), allow(dead_code))]
const PUMP_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);

/// Run `step` while `pending` says there is more, for no longer than `budget`.
#[cfg_attr(not(all(feature = "webview", target_os = "linux")), allow(dead_code))]
fn drain(mut pending: impl FnMut() -> bool, mut step: impl FnMut(), budget: std::time::Duration) -> usize {
    let until = std::time::Instant::now() + budget;
    let mut n = 0;
    while pending() && std::time::Instant::now() < until {
        step();
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_that_never_empties_still_lets_the_frame_end() {
        let t = std::time::Instant::now();
        let n = drain(|| true, || std::thread::sleep(std::time::Duration::from_millis(1)), PUMP_BUDGET);
        assert!(n > 0 && t.elapsed() < std::time::Duration::from_millis(50), "{n} steps in {:?}", t.elapsed());
    }

    #[test]
    fn a_queue_that_empties_is_drained_to_the_end() {
        let left = std::cell::Cell::new(5);
        let n = drain(|| left.get() > 0, || left.set(left.get() - 1), PUMP_BUDGET);
        assert_eq!((n, left.get()), (5, 0));
    }
}

/// Why the panel could not show a site inside Cove, in a sentence that says
/// what would fix it - not "this build has no embedded browser", which left
/// the person with nothing to do (operator, 2026-11-20).
pub fn why_not() -> String {
    #[cfg(all(feature = "webview", any(target_os = "macos", target_os = "linux")))]
    {
        if cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_none() {
            return "This Wayland session has no XWayland, which Cove's site view needs - enable XWayland and start Cove again.".into();
        }
        if cfg!(target_os = "linux") {
            return "WebKitGTK 4.1 could not start here - install webkit2gtk-4.1 (libwebkit2gtk-4.1-0) and start Cove again.".into();
        }
        return "The system web view could not start.".into();
    }
    #[cfg(not(all(feature = "webview", any(target_os = "macos", target_os = "linux"))))]
    {
        if cfg!(windows) {
            return "Cove for Windows shows sites in your browser.".into();
        }
        "This copy of Cove is the server build, which has no site view - install the desktop Cove (ndexr.io/install.sh).".into()
    }
}

/// The App panel wants the site at `rect`. False when this build or display
/// has no embedded browser (built without `webview`, Windows, Wayland): the
/// panel then offers a link.
pub fn place(ctx: &egui::Context, rect: egui::Rect, url: &str, seq: u64) -> bool {
    place_in("app", ctx, rect, url, seq)
}

/// Same, for the panel named `slot` (each panel keeps a webview of its own).
pub fn place_in(slot: &'static str, ctx: &egui::Context, rect: egui::Rect, url: &str, seq: u64) -> bool {
    #[cfg(all(feature = "webview", any(target_os = "macos", target_os = "linux")))]
    if imp::supported() {
        WANT.with(|w| {
            let mut w = w.borrow_mut();
            w.retain(|(s, _)| *s != slot);
            w.push((slot, Want { rect, zoom: ctx.zoom_factor(), url: url.to_owned(), seq }));
        });
        return true;
    }
    let _ = (slot, ctx, rect, url, seq);
    false
}

/// After every frame: show the webview where the panel asked this frame (made
/// on first use, reloaded when the panel's ⟳ or a save bumps `seq`), or hide
/// it - when the App tab is not showing, or a dialog is open (`hide`).
pub fn end_frame(ctx: &egui::Context, frame: &eframe::Frame, hide: bool) {
    let mut want = WANT.with(|w| std::mem::take(&mut *w.borrow_mut()));
    if hide {
        want.clear();
    }
    #[cfg(all(feature = "webview", any(target_os = "macos", target_os = "linux")))]
    imp::VIEW.with(|v| {
        let mut views = v.borrow_mut();
        // Not asked for this frame: hidden, kept for when its panel shows again.
        for (slot, s) in views.iter_mut() {
            if s.visible && !want.iter().any(|(w, _)| w == slot) {
                let _ = s.view.set_visible(false);
                s.visible = false;
            }
        }
        for (slot, w) in want {
            let b = imp::bounds(w.rect, w.zoom);
            match views.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, s)) => {
                    // Only a new place is told: each telling is a GTK resize
                    // and a round trip to the X server.
                    if s.at != (w.rect, w.zoom) || !s.visible {
                        let _ = s.view.set_bounds(b);
                        s.at = (w.rect, w.zoom);
                    }
                    if !s.visible {
                        let _ = s.view.set_visible(true);
                        s.visible = true;
                    }
                    if s.url != w.url {
                        let _ = s.view.load_url(&w.url);
                        s.url = w.url;
                        s.seq = w.seq;
                    } else if s.seq != w.seq {
                        let _ = s.view.reload();
                        s.seq = w.seq;
                    }
                }
                None => match imp::build(frame, &w.url, b) {
                    Some(view) => views.push((slot, imp::Shown { view, url: w.url, seq: w.seq, visible: true, at: (w.rect, w.zoom) })),
                    None => imp::BROKEN.with(|x| x.set(true)),
                },
            }
        }
    });
    let _ = ctx;
    #[cfg(not(all(feature = "webview", any(target_os = "macos", target_os = "linux"))))]
    let _ = (frame, want);
}

/// Turn GTK's loop once and say when to turn it next: 16 ms while a page
/// shows, four times a second while one is kept hidden, None before the first
/// page. Called by the window's own event loop (desktop/turn.rs), never by a
/// frame.
#[cfg(all(feature = "webview", target_os = "linux"))]
pub fn turn() -> Option<std::time::Duration> {
    if !gtk::is_initialized_main_thread() {
        return None;
    }
    imp::pump();
    let shown = imp::VIEW.with_borrow(|v| v.iter().any(|(_, s)| s.visible));
    Some(std::time::Duration::from_millis(if shown { 16 } else { 250 }))
}

/// Whether F11 waits for a frame to answer it.
#[cfg(all(feature = "webview", target_os = "linux"))]
pub fn f11_waiting() -> bool {
    F11.get()
}
