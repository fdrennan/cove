//! Paste on a phone (operator, 2026-11-16: "I can't tap to paste in the agent
//! thread window"). egui types through one hidden input, so iOS never offers
//! its Paste menu over a Cove box. A composer draws its own Paste button and
//! `place`s web/index.html's `covePaste` button, transparent, over it every
//! frame: the tap lands on a real button, the browser lets it read the
//! clipboard, and `take` hands the text to that composer. Touch screens only
//! (`wanted`): a desk has Ctrl/⌘+V, which egui already reads.

use eframe::egui;

/// A touch screen, where the composer shows Paste.
pub fn wanted() -> bool {
    imp::call("wanted", &[]).is_some_and(|s| !s.is_empty())
}

/// Lay the real button over `rect` (egui points) for this frame.
pub fn place(ctx: &egui::Context, id: &str, rect: egui::Rect) {
    let z = ctx.zoom_factor();
    let n = |v: f32| (v * z) as f64;
    imp::place(id, [n(rect.left()), n(rect.top()), n(rect.width()), n(rect.height())]);
}

/// What was pasted into `id` since the last frame: the text, or Err(why).
pub fn take(id: &str) -> Option<Result<String, String>> {
    let t = imp::call("take", &[id])?;
    Some(match t.strip_prefix("ERROR:") {
        Some(e) => Err(e.to_owned()),
        None => Ok(t),
    })
}

/// A Paste button on a touch screen, and what was pasted through it. The real
/// button steps aside while anything covers this one, or it is scrolled away.
pub fn button(ui: &mut egui::Ui, id: &str, size: egui::Vec2) -> Option<Result<String, String>> {
    if !wanted() {
        return None;
    }
    let r = ui.add_sized(size, egui::Button::new("Paste")).rect;
    let ctx = ui.ctx().clone();
    let on_top = ctx.layer_id_at(r.center()).is_none_or(|l| l == ui.layer_id());
    if on_top && ui.clip_rect().contains_rect(r) && !ctx.any_popup_open() {
        place(&ctx, id, r);
    }
    take(id)
}

/// A one-line field with Paste beside it on a touch screen. True when its text
/// changed; `enter` says Enter was pressed in it.
pub fn field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str, secret: bool, enter: &mut bool) -> bool {
    let mut changed = false;
    let mut failed = None;
    ui.horizontal(|ui| {
        let side = if wanted() { 70.0 + ui.spacing().item_spacing.x } else { 0.0 };
        let edit = egui::TextEdit::singleline(text).id_salt(id).hint_text(hint).password(secret).font(egui::FontId::monospace(14.0)).vertical_align(egui::Align::Center);
        let r = ui.add_sized([(ui.available_width() - side).max(80.0), 40.0], edit);
        changed = r.changed();
        *enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        match button(ui, id, egui::vec2(70.0, 40.0)) {
            Some(Ok(t)) => {
                *text = t;
                changed = true;
            }
            Some(Err(e)) => failed = Some(e),
            None => {}
        }
    });
    if let Some(e) = failed {
        ui.label(e);
    }
    changed
}

/// After every frame: buttons not placed this frame step aside.
pub fn end_frame() {
    let _ = imp::call("end", &[]);
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use wasm_bindgen::{JsCast, JsValue};

    fn obj() -> Option<JsValue> {
        let w = web_sys::window()?;
        let m = js_sys::Reflect::get(&w, &"covePaste".into()).ok()?;
        (!m.is_undefined() && !m.is_null()).then_some(m)
    }

    fn func(name: &str) -> Option<(JsValue, js_sys::Function)> {
        let m = obj()?;
        let f = js_sys::Reflect::get(&m, &name.into()).ok()?.dyn_into().ok()?;
        Some((m, f))
    }

    pub fn call(name: &str, args: &[&str]) -> Option<String> {
        let (m, f) = func(name)?;
        let a: js_sys::Array = args.iter().map(|s| JsValue::from_str(s)).collect();
        f.apply(&m, &a).ok()?.as_string()
    }

    pub fn place(id: &str, r: [f64; 4]) {
        if let Some((m, f)) = func("place") {
            let a = js_sys::Array::of5(&id.into(), &r[0].into(), &r[1].into(), &r[2].into(), &r[3].into());
            let _ = f.apply(&m, &a);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    pub fn call(_: &str, _: &[&str]) -> Option<String> {
        None
    }
    pub fn place(_: &str, _: [f64; 4]) {}
}
