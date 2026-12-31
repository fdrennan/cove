//! Profile pictures as drawn: `look::paint_avatar` asks here for a person's
//! picture and draws their initials until it is in. Kept once for the whole
//! window, by username. Painting has no way to the server, so it leaves the
//! name in `wanted` and whoever polls (Messages, the Account page) fetches.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, TextureHandle, TextureId};

use crate::api::messenger::{Picture, PictureFrom, Query, PICTURES_MAX};
use crate::backend::Backend;

/// Seconds a picture is shown before it is asked for again, and seconds until
/// one that could not be asked for is.
const FRESH: f64 = 600.0;
const AGAIN: f64 = 60.0;

#[derive(Default)]
struct Pictures {
    wanted: BTreeSet<String>,
    have: HashMap<String, Kept>,
}

#[derive(Clone)]
struct Kept {
    pic: Option<TextureHandle>,
    from: PictureFrom,
    google: bool,
    /// When it is asked for again (egui's clock).
    due: f64,
}

fn all(ctx: &egui::Context) -> Arc<Mutex<Pictures>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Pictures>>>(egui::Id::new("profile-pictures")).clone())
}

fn kept(ctx: &egui::Context, who: &str) -> Option<Kept> {
    let who = who.to_lowercase();
    let now = ctx.input(|i| i.time);
    let all = all(ctx);
    let mut a = all.lock().unwrap();
    let k = a.have.get(&who).cloned();
    if k.as_ref().is_none_or(|k| k.due <= now) {
        a.wanted.insert(who);
    }
    k
}

/// `who`'s picture, when it is in and they have one.
pub fn of(ctx: &egui::Context, who: &str) -> Option<TextureId> {
    kept(ctx, who)?.pic.map(|t| t.id())
}

/// Where `who`'s picture comes from and whether Google has one, once known.
pub fn source(ctx: &egui::Context, who: &str) -> Option<(PictureFrom, bool)> {
    kept(ctx, who).map(|k| (k.from, k.google))
}

/// Ask again for `who`'s picture: they changed it. The old one stays until then.
pub fn changed(ctx: &egui::Context, who: &str) {
    all(ctx).lock().unwrap().wanted.insert(who.to_lowercase());
    ctx.request_repaint();
}

/// The next names to ask for, each marked asked so that no frame asks twice.
fn next(a: &mut Pictures, now: f64) -> Vec<String> {
    let mut who = Vec::new();
    while who.len() < PICTURES_MAX {
        let Some(w) = a.wanted.pop_first() else { break };
        a.have.entry(w.clone()).or_insert(Kept { pic: None, from: PictureFrom::Initials, google: false, due: 0.0 }).due = now + AGAIN;
        who.push(w);
    }
    who
}

/// Fetch what was wanted since the last call; nothing to do costs nothing.
pub fn fetch(ctx: &egui::Context, backend: &Backend) {
    let now = ctx.input(|i| i.time);
    let all = all(ctx);
    let who = next(&mut all.lock().unwrap(), now);
    if who.is_empty() {
        return;
    }
    let (c, asked) = (ctx.clone(), who.clone());
    backend.query(crate::api::Query::Messenger { ask: Query::Pictures { who } }, ctx, move |r: Result<Vec<Picture>, String>| {
        // An older server, or none reachable: initials, and asked again later.
        let Ok(got) = r else { return };
        let mut a = all.lock().unwrap();
        for w in asked {
            let p = got.iter().find(|p| p.who.eq_ignore_ascii_case(&w));
            let pic = p.and_then(|p| crate::api::b64_decode(&p.data)).filter(|b| !b.is_empty()).and_then(|b| super::media::decode(&b, 512)).map(|img| {
                let o = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                c.load_texture(format!("picture-{w}"), img, o)
            });
            a.have.insert(w, Kept { pic, from: p.map_or(PictureFrom::Initials, |p| p.from), google: p.is_some_and(|p| p.google), due: now + FRESH });
        }
        c.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_asked_for_once_and_in_turns() {
        let ctx = egui::Context::default();
        assert!(of(&ctx, "Ada").is_none() && of(&ctx, "ada").is_none());
        let a = all(&ctx);
        let mut a = a.lock().unwrap();
        assert_eq!(next(&mut a, 0.0), ["ada"]);
        drop(a);
        assert!(of(&ctx, "ada").is_none());
        let a = all(&ctx);
        assert!(next(&mut a.lock().unwrap(), 0.0).is_empty(), "asked already");
        changed(&ctx, "ada");
        for i in 0..PICTURES_MAX + 5 {
            changed(&ctx, &format!("u{i}"));
        }
        let mut a = a.lock().unwrap();
        assert_eq!((next(&mut a, 0.0).len(), next(&mut a, 0.0).len(), next(&mut a, 0.0).len()), (PICTURES_MAX, 6, 0));
    }
}
