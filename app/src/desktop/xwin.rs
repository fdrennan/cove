//! Full screen on X11 (and XWayland), asked of the window manager itself.
//!
//! winit keeps its own copy of "is this window full screen" and on X11 never
//! hears when the desktop changes it (a window menu, a shortcut, a tiling
//! rule). Asked for what it believed was already so, it did nothing: after the
//! desktop put Cove full screen, the first F11 was ignored (reproduced with
//! xfwm4, 2026-12-23). `_NET_WM_STATE` on the window is the one true copy, so
//! it is read and toggled there, and winit is never told.

use std::cell::RefCell;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window};
use x11rb::rust_connection::RustConnection;

struct X {
    conn: RustConnection,
    root: Window,
    window: Window,
    state: Atom,
    fullscreen: Atom,
}

thread_local! {
    static X: RefCell<Option<X>> = const { RefCell::new(None) };
}

/// Cove's own X11 window, once it is known. A display that does not answer
/// leaves `fullscreen` and `toggle_fullscreen` saying None / false.
pub(crate) fn set_window(window: u64) {
    let open = || -> Option<X> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |n: &[u8]| Some(conn.intern_atom(false, n).ok()?.reply().ok()?.atom);
        let (state, fullscreen) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_FULLSCREEN")?);
        Some(X { root, window: u32::try_from(window).ok()?, state, fullscreen, conn })
    };
    X.set(open());
}

/// Whether the window manager has the window full screen. None off X11.
pub(crate) fn fullscreen() -> Option<bool> {
    X.with_borrow(|x| {
        let x = x.as_ref()?;
        let r = x.conn.get_property(false, x.window, x.state, AtomEnum::ATOM, 0, 64).ok()?.reply().ok()?;
        Some(r.value32().is_some_and(|mut v| v.any(|a| a == x.fullscreen)))
    })
}

/// Ask the window manager to flip it. False off X11: ask winit instead.
pub(crate) fn toggle_fullscreen() -> bool {
    X.with_borrow(|x| {
        let Some(x) = x.as_ref() else { return false };
        const TOGGLE: u32 = 2;
        const FROM_APP: u32 = 1;
        let ev = ClientMessageEvent::new(32, x.window, x.state, [TOGGLE, x.fullscreen, 0, FROM_APP, 0]);
        x.conn.send_event(false, x.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev).is_ok() && x.conn.flush().is_ok()
    })
}

/// The newest mapped window whose class is `class`, and its size: what
/// desktop/play.rs opened. Read through the whole tree, since a window manager
/// puts each window inside a frame of its own.
pub(crate) fn by_class(class: &str) -> Option<(u64, (u32, u32))> {
    use x11rb::protocol::xproto::MapState;
    X.with_borrow(|x| {
        let x = x.as_ref()?;
        let (mut found, mut left) = (None, vec![(x.root, 0)]);
        while let Some((w, depth)) = left.pop() {
            let c = x.conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).ok().and_then(|r| r.reply().ok()).map(|r| r.value).unwrap_or_default();
            if c.split(|b| *b == 0).any(|part| part == class.as_bytes()) {
                let seen = x.conn.get_window_attributes(w).ok().and_then(|r| r.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE);
                let size = x.conn.get_geometry(w).ok().and_then(|r| r.reply().ok()).map(|g| (u32::from(g.width), u32::from(g.height)));
                // Menus and tips carry the class too; none is this large.
                if let Some(size) = size.filter(|s| seen && s.0 >= 300 && s.1 >= 200) {
                    found = found.max(Some((u64::from(w), size)));
                }
                continue;
            }
            if depth < 4 {
                left.extend(x.conn.query_tree(w).ok().and_then(|r| r.reply().ok()).map(|r| r.children).unwrap_or_default().into_iter().map(|k| (k, depth + 1)));
            }
        }
        found
    })
}
