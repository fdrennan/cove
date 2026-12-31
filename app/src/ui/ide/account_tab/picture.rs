//! Profile picture: the one people see beside your name. Google's from the
//! sign-in first; choose another, or your initials, here.

use super::*;
use crate::api::messenger::{self, Done, PictureFrom, PICTURE_MAX};
use crate::ui::messenger::{look, pictures};

#[derive(Default)]
pub struct PicturePane {
    /// The file picked, or why it was not taken, until the next frame.
    picked: Slot<Result<Vec<u8>, String>>,
    /// How the last change went: its words, and whether it took.
    said: Slot<(String, bool)>,
    busy: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Pick,
    Google,
    Initials,
}

fn card(ui: &mut egui::Ui, me: &str, from: PictureFrom, google: bool, busy: bool, said: Option<&(String, bool)>) -> Option<Act> {
    let mut act = None;
    section(ui, "Profile picture", "", |_| {}, |ui| {
        padded(ui, |ui| {
            ui.horizontal_top(|ui| {
                look::avatar(ui, me, 64.0, false);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(match from {
                        PictureFrom::Chosen => "The picture you chose",
                        PictureFrom::Google => "Your Google picture",
                        PictureFrom::Initials => "Your initials",
                    }).size(13.5).color(theme::text_strong()));
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if quiet_button(ui, "Choose a picture…", theme::primary(), true).clicked() {
                                act = Some(Act::Pick);
                            }
                            if google && from != PictureFrom::Google && quiet_button(ui, "Use my Google picture", theme::text(), false).clicked() {
                                act = Some(Act::Google);
                            }
                            if from != PictureFrom::Initials && quiet_button(ui, "Use my initials", theme::text(), false).clicked() {
                                act = Some(Act::Initials);
                            }
                            if busy {
                                ui.add(crate::ui::kit::spinner::Spinner::new());
                            }
                        });
                    });
                });
            });
            match said {
                Some((s, true)) => _ = ui.label(RichText::new(s).size(13.0).color(theme::text())),
                Some((s, false)) => banner(ui, s, theme::alt()),
                None => {}
            }
        });
    });
    act
}

impl PicturePane {
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, me: &str) {
        let picked = self.picked.lock().unwrap().take();
        match picked {
            Some(Ok(b)) => self.ask(ctx, backend, me, messenger::Query::PictureChoose { data: crate::api::b64_encode(&b) }),
            Some(Err(e)) => *self.said.lock().unwrap() = Some((e, false)),
            None => {}
        }
        let busy = self.busy.load(Ordering::Relaxed);
        let (from, google) = pictures::source(ctx, me).unwrap_or_default();
        let said = self.said.lock().unwrap().clone();
        match card(ui, me, from, google, busy, said.as_ref()) {
            Some(Act::Pick) => self.pick(ctx),
            Some(Act::Google) => self.ask(ctx, backend, me, messenger::Query::PictureDrop { google: true }),
            Some(Act::Initials) => self.ask(ctx, backend, me, messenger::Query::PictureDrop { google: false }),
            None => {}
        }
        pictures::fetch(ctx, backend);
    }

    fn pick(&self, ctx: &egui::Context) {
        let (slot, ctx) = (self.picked.clone(), ctx.clone());
        let pick = async move {
            let Some(files) = crate::ui::kit::pick::files("Choose your profile picture", false).await else { return };
            let Some(f) = files.into_iter().next() else { return };
            let b = f.read().await;
            *slot.lock().unwrap() = Some(if b.len() > PICTURE_MAX { Err(format!("{} is over {} MB", f.file_name(), PICTURE_MAX >> 20)) } else { Ok(b) });
            ctx.request_repaint();
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || pollster::block_on(pick));
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(pick);
    }

    fn ask(&self, ctx: &egui::Context, backend: &Backend, me: &str, q: messenger::Query) {
        self.busy.store(true, Ordering::Relaxed);
        *self.said.lock().unwrap() = None;
        let (said, busy, c, me) = (self.said.clone(), self.busy.clone(), ctx.clone(), me.to_owned());
        backend.query(Query::Messenger { ask: q }, ctx, move |r: Result<Done, String>| {
            busy.store(false, Ordering::Relaxed);
            let d = r.unwrap_or_else(|e| Done { ok: false, msg: e });
            if d.ok {
                pictures::changed(&c, &me);
            }
            *said.lock().unwrap() = Some((d.msg, d.ok));
            c.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(w: f32, from: PictureFrom, google: bool, click: Option<egui::Pos2>) -> (Option<Act>, egui::Rect, Vec<(String, egui::Rect)>) {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (mut act, mut used) = (None, egui::Rect::NOTHING);
        let mut texts = Vec::new();
        for i in 0..4 {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, 600.0))), ..Default::default() };
            if let (Some(p), true) = (click, i > 0) {
                input.events.push(egui::Event::PointerMoved(p));
                if i > 1 {
                    input.events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: i == 2, modifiers: Default::default() });
                }
            }
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.scope(|ui| card(ui, "ada", from, google, false, None));
                act = act.or(r.inner);
                used = r.response.rect;
            });
            texts = out.shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())), _ => None }).collect();
            out.textures_delta.clear();
        }
        (act, used, texts)
    }

    #[test]
    fn each_state_offers_the_others_and_fits_a_phone() {
        for (from, google, want) in [
            (PictureFrom::Google, true, vec!["Choose a picture…", "Use my initials"]),
            (PictureFrom::Chosen, true, vec!["Choose a picture…", "Use my Google picture", "Use my initials"]),
            (PictureFrom::Chosen, false, vec!["Choose a picture…", "Use my initials"]),
            (PictureFrom::Initials, true, vec!["Choose a picture…", "Use my Google picture"]),
        ] {
            for w in [320.0, 1000.0] {
                let (_, used, texts) = draw(w, from, google, None);
                assert!(used.right() <= w + 0.5, "{from:?} at {w}: {used:?}");
                assert!(texts.iter().all(|(_, r)| r.right() <= w), "{texts:?}");
                let buttons: Vec<&str> = texts.iter().map(|t| t.0.as_str()).filter(|t| t.starts_with("Use my ") || t.starts_with("Choose")).collect();
                assert_eq!(buttons, want, "{from:?}");
            }
        }
        let (_, _, texts) = draw(320.0, PictureFrom::Chosen, true, None);
        for (text, want) in [("Choose a picture…", Act::Pick), ("Use my Google picture", Act::Google), ("Use my initials", Act::Initials)] {
            let at = texts.iter().find(|t| t.0 == text).unwrap().1.center();
            assert_eq!(draw(320.0, PictureFrom::Chosen, true, Some(at)).0, Some(want));
        }
    }
}
