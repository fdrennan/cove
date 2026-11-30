//! A site's own icon, for tabs and the sidebar (operator, 2026-11-30: "less
//! framework and more whatever the site is for the user"). The 64 px PNG that
//! scripts/site-identity.py makes in <domain>/.cove/site/, asked of the server
//! once per site (Query::SiteIcon) and kept as a texture, as frameworks.rs keeps
//! the marks. Until it arrives, or for a site with none, `draw` returns false and
//! the caller draws the framework's mark.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

use crate::api::{PlotData, Query};
use crate::backend::Backend;

enum Slot {
    Asked,
    Bytes(Vec<u8>),
    Missing,
}

fn slots() -> &'static Mutex<HashMap<String, Slot>> {
    static S: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Draw `host`'s icon at `size` filling `ui`; true when it was drawn.
pub fn draw(ui: &mut egui::Ui, backend: &Backend, host: &str, size: f32) -> bool {
    let id = egui::Id::new(("site-icon", host));
    let tex = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id));
    let tex = match tex {
        Some(t) => t,
        None => {
            let mut m = slots().lock().unwrap();
            match m.get(host) {
                Some(Slot::Bytes(b)) => {
                    let Some(img) = image::load_from_memory_with_format(b, image::ImageFormat::Png).ok().map(|i| i.to_rgba8()) else {
                        m.insert(host.to_owned(), Slot::Missing);
                        return false;
                    };
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    let t = ui.ctx().load_texture(format!("site-icon-{host}"), ci, egui::TextureOptions::LINEAR);
                    ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                    t
                }
                Some(_) => return false,
                None => {
                    m.insert(host.to_owned(), Slot::Asked);
                    let h = host.to_owned();
                    let ctx = ui.ctx().clone();
                    backend.query(Query::SiteIcon { host: host.to_owned() }, ui.ctx(), move |r: Result<PlotData, String>| {
                        let slot = r.ok().and_then(|p| crate::api::b64_decode(&p.png_b64)).map_or(Slot::Missing, Slot::Bytes);
                        slots().lock().unwrap().insert(h, slot);
                        ctx.request_repaint();
                    });
                    return false;
                }
            }
        }
    };
    ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(size, size))).corner_radius(size * 0.22));
    true
}
