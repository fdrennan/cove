//! Photos, voice messages, audio, video and documents in Chats (operator,
//! 2026-12-13: "improve it so that we can share images, audio, etc all like
//! what whatsapp would allow someone to use/send").
//!
//! A file in a chat is the platform's 'file' row, named for the file, its
//! bytes in the server's Chat files (host/messenger/db.rs `send_file`), as
//! Cove's earlier Messages kept them. What it is comes from its name, the way
//! the chat list's preview says it (db.rs `STAMP`): a voice message is a
//! recording named `voice-<time>.<ext>`.
//!
//! Sending: 📎 picks files, a file dropped on the window or an image pasted
//! comes in too; each waits over the box, where the text typed goes with the
//! first as its caption. The mic records a voice message (web/index.html
//! `coveMic`, the agent's recorder) and sends it when it stops.
//! Seeing: a photo in its bubble, full size on a click; voice and audio play
//! in the page (`covePlay`); video and documents open the way the device
//! opens them, and every file can be saved.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use super::chats::{paint_ticks, Look};
use super::{look, Net, Slot};
use crate::api::messenger::{Message, Query};
use crate::ui::kit::icons::{self, Glyph};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Photo,
    Voice,
    Audio,
    Video,
    Document,
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

/// What a file is, by its name.
pub fn kind(name: &str) -> Kind {
    let e = ext(name);
    if name.to_ascii_lowercase().starts_with("voice-") && matches!(e.as_str(), "webm" | "m4a" | "ogg" | "mp4" | "wav") {
        return Kind::Voice;
    }
    match e.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Kind::Photo,
        "mp4" | "mov" | "webm" | "m4v" => Kind::Video,
        "mp3" | "m4a" | "ogg" | "oga" | "opus" | "wav" | "aac" | "flac" => Kind::Audio,
        _ => Kind::Document,
    }
}

/// The type a browser is told a file is. Anything a page could run when
/// opened (HTML, SVG, XML, scripts) is handed over as plain bytes, so it
/// downloads instead: opened from Cove's own origin it would run as Cove.
pub fn mime(name: &str) -> &'static str {
    let voice = kind(name) == Kind::Voice;
    match ext(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "mp4" if voice => "audio/mp4",
        "webm" if voice => "audio/webm",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "r" | "py" | "jl" | "rs" | "toml" | "yaml" | "yml" | "json" => "text/plain",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    }
}

/// A file's kind in a word or two, under its name.
fn word(name: &str) -> String {
    match kind(name) {
        Kind::Photo => "Photo".into(),
        Kind::Voice => "Voice message".into(),
        Kind::Audio => "Audio".into(),
        Kind::Video => "Video".into(),
        Kind::Document => match ext(name).as_str() {
            "" => "Document".into(),
            e => format!("{} document", e.to_uppercase()),
        },
    }
}

/// A file as it came back: its bytes as base64 (what covePlay plays and what
/// a save decodes), and a photo already decoded for the screen.
pub struct Got {
    name: String,
    b64: String,
    image: Option<egui::ColorImage>,
}

impl Got {
    fn new(a: crate::api::Attachment) -> Got {
        let image = (kind(&a.name) == Kind::Photo).then(|| a.bytes().and_then(|b| decode(&b, 1600))).flatten();
        Got { name: a.name, b64: a.data, image }
    }
    fn bytes(&self) -> Vec<u8> {
        crate::api::b64_decode(&self.b64).unwrap_or_default()
    }
}

/// A picture's pixels, no side longer than `max` (a phone's 4000 px photo
/// would be 64 MB on the GPU).
pub(super) fn decode(bytes: &[u8], max: u32) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// What to do with a file once it is here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Play,
    Open,
    Save,
}

/// A file waiting over the box to be sent.
pub struct Staged {
    name: String,
    bytes: Vec<u8>,
    thumb: Option<egui::TextureHandle>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Rec {
    #[default]
    Idle,
    /// Recording since this time.
    On(f64),
    /// Stopped; the browser is packing it. Sent when it comes, unless cancelled.
    Packing { send: bool },
}

#[derive(Default)]
pub struct Media {
    got: HashMap<i64, Slot<Arc<Got>>>,
    tex: HashMap<i64, egui::TextureHandle>,
    /// The voice message or audio playing (or paused) in the page.
    playing: Option<(i64, bool)>,
    /// Asked of a file not here yet: done when it comes.
    pending: Option<(i64, Act)>,
    /// The photo open full size.
    view: Option<i64>,
    pub staged: Vec<Staged>,
    picked: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    rec: Rec,
}

impl Media {
    /// The file `id`, asked for once; None until it comes.
    fn fetch(&mut self, net: &Net, id: i64) -> Option<Result<Arc<Got>, String>> {
        let slot = self.got.entry(id).or_insert_with(|| {
            let s: Slot<Arc<Got>> = Default::default();
            let s2 = s.clone();
            net.ask(&Query::File { id }, move |r: Result<crate::api::Attachment, String>| *s2.lock().unwrap() = Some(r.map(|a| Arc::new(Got::new(a)))));
            s
        });
        slot.lock().unwrap().clone()
    }

    fn texture(&mut self, ctx: &egui::Context, id: i64, got: &Got) -> Option<egui::TextureHandle> {
        if let Some(t) = self.tex.get(&id) {
            return Some(t.clone());
        }
        let t = ctx.load_texture(format!("chat-photo-{id}"), got.image.clone()?, egui::TextureOptions::LINEAR);
        self.tex.insert(id, t.clone());
        Some(t)
    }

    /// Do `act` with file `id` now if it is here, else when it comes.
    fn act(&mut self, ctx: &egui::Context, net: &Net, id: i64, act: Act) {
        match self.fetch(net, id) {
            Some(Ok(g)) => self.run(ctx, net, id, &g, act),
            Some(Err(e)) => net.say(e, false),
            None => self.pending = Some((id, act)),
        }
    }

    fn run(&mut self, ctx: &egui::Context, net: &Net, id: i64, g: &Got, act: Act) {
        match act {
            Act::Play if js::can_play() => {
                js::play(&g.b64, mime(&g.name));
                self.playing = Some((id, false));
            }
            // No player in the desktop app: the system's, as Open does.
            Act::Play | Act::Open => crate::ui::kit::pick::open_bytes(ctx, &g.name, mime(&g.name), g.bytes()),
            Act::Save => crate::ui::kit::pick::save_bytes(&g.name, mime(&g.name), g.bytes()),
        }
        let _ = net;
    }

    /// Every frame Chats is drawn: what was asked of files that have come,
    /// the player's end, picked files and a finished recording.
    pub fn tick(&mut self, ctx: &egui::Context, net: &Net, chat: &str) {
        if let Some((id, act)) = self.pending {
            if let Some(r) = self.got.get(&id).and_then(|s| s.lock().unwrap().clone()) {
                self.pending = None;
                match r {
                    Ok(g) => self.run(ctx, net, id, &g, act),
                    Err(e) => net.say(e, false),
                }
            }
        }
        if let Some((_, paused)) = self.playing {
            if js::ended() {
                self.playing = None;
            } else if !paused {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
        let picked: Vec<(String, Vec<u8>)> = std::mem::take(&mut *self.picked.lock().unwrap());
        for (name, bytes) in picked {
            self.stage(ctx, net, name, bytes);
        }
        // An image pasted while a chat is open is for it (app.rs holds the
        // IDE's hands off while Messages is open).
        if !chat.is_empty() {
            while let Some(shot) = crate::ui::kit::shots::take() {
                use crate::ui::kit::shots::Shot;
                match shot {
                    Shot::Pasted(u) | Shot::Site(u) => {
                        let name = crate::ui::kit::shots::name("pasted", &u);
                        if let Some(b) = from_data_url(&u) {
                            self.stage(ctx, net, name, b);
                        }
                    }
                    Shot::File(n, u) => {
                        if let Some(b) = from_data_url(&u) {
                            self.stage(ctx, net, n, b);
                        }
                    }
                    Shot::Error(e) => net.say(e, false),
                }
            }
        }
        match self.rec {
            Rec::On(_) => {
                // A refusal (no microphone allowed) comes while it "records".
                if let Some(r) = js::mic_take() {
                    self.rec = Rec::Idle;
                    net.say(r.trim_start_matches("ERROR:").to_owned(), false);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            Rec::Packing { send } => {
                if let Some(r) = js::mic_take() {
                    self.rec = Rec::Idle;
                    match r.strip_prefix("ERROR:") {
                        Some(e) => net.say(e.to_owned(), false),
                        None if send && !chat.is_empty() => {
                            let name = format!("voice-{}.{}", js::stamp(), clip_ext(&r));
                            net.act(&Query::SendFile { chat: chat.to_owned(), name, data: r, caption: String::new() }, |_| ());
                        }
                        None => {}
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Rec::Idle => {}
        }
    }

    /// A file over the box, if it is not too big to send.
    fn stage(&mut self, ctx: &egui::Context, net: &Net, name: String, bytes: Vec<u8>) {
        if bytes.len() > crate::api::DM_FILE_MAX {
            net.say(format!("{name}: files in Chat are up to {} MB", crate::api::DM_FILE_MAX >> 20), false);
            return;
        }
        let thumb = (kind(&name) == Kind::Photo).then(|| decode(&bytes, 240)).flatten().map(|img| ctx.load_texture(format!("chat-staged-{name}-{}", bytes.len()), img, egui::TextureOptions::LINEAR));
        self.staged.push(Staged { name, bytes, thumb });
    }

    /// 📎: files from this device, any number.
    pub fn pick(&self, ctx: &egui::Context) {
        let (slot, ctx) = (self.picked.clone(), ctx.clone());
        let pick = async move {
            let Some(files) = crate::ui::kit::pick::files("Send in Messages", true).await else { return };
            for f in files {
                let b = f.read().await;
                slot.lock().unwrap().push((f.file_name(), b));
            }
            ctx.request_repaint();
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || pollster::block_on(pick));
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(pick);
    }

    /// Files dropped on the window while a chat is open.
    pub fn take_dropped(&mut self, ctx: &egui::Context) {
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let name = f.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
            let (slot, c) = (self.picked.clone(), ctx.clone());
            let land = move |r: Result<Vec<u8>, String>| {
                if let Ok(b) = r {
                    slot.lock().unwrap().push((name, b));
                }
                c.request_repaint();
            };
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || land(f.bytes().map_err(|e| e.to_string())));
            #[cfg(target_arch = "wasm32")]
            wasm_bindgen_futures::spawn_local(async move { land(f.bytes_async().await.map_err(|e| e.to_string())) });
        }
    }

    /// Send what waits over the box: `caption` goes with the first file.
    pub fn send_staged(&mut self, net: &Net, chat: &str, caption: String) {
        let mut caption = Some(caption);
        for s in self.staged.drain(..) {
            let data = crate::api::b64_encode(&s.bytes);
            net.act(&Query::SendFile { chat: chat.to_owned(), name: s.name, data, caption: caption.take().unwrap_or_default() }, |_| ());
        }
    }

    pub fn recording(&self) -> bool {
        self.rec != Rec::Idle
    }

    pub fn can_record() -> bool {
        js::can_record()
    }

    pub fn record(&mut self, now: f64) {
        if self.rec == Rec::Idle && js::mic("start") {
            self.rec = Rec::On(now);
        }
    }

    pub fn stop(&mut self, send: bool) {
        if let Rec::On(_) = self.rec {
            js::mic("stop");
            self.rec = Rec::Packing { send };
        }
    }

    /// "0:07" recorded so far, or "" when not recording.
    pub fn recorded(&self, now: f64) -> String {
        match self.rec {
            Rec::On(t) => clock(now - t),
            Rec::Packing { .. } => "…".into(),
            Rec::Idle => String::new(),
        }
    }

    /// What waits over the box: a thumbnail or a file's name, with × to drop it.
    pub fn staged_ui(&mut self, ui: &mut egui::Ui) {
        if self.staged.is_empty() {
            return;
        }
        let mut drop = None;
        egui::ScrollArea::horizontal().id_salt("chat-staged").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, s) in self.staged.iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(if s.thumb.is_some() { 96.0 } else { 200.0 }, 96.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 10.0, look::pane());
                    p.rect_stroke(rect, 10.0, Stroke::new(1.0, look::line()), egui::StrokeKind::Inside);
                    match &s.thumb {
                        Some(t) => {
                            let fit = fit(t.size_vec2(), rect.shrink(4.0).size());
                            egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).corner_radius(8).paint_at(ui, Rect::from_center_size(rect.center(), fit));
                        }
                        None => {
                            icons::paint(p, Rect::from_center_size(rect.left_center() + egui::vec2(28.0, 0.0), Vec2::splat(28.0)), glyph(kind(&s.name)), look::accent());
                            let x = rect.left() + 52.0;
                            p.galley(Pos2::new(x, rect.top() + 28.0), p.layout_job(look::one_line(&s.name, 13.5, look::text(), rect.right() - x - 8.0)), look::text());
                            p.text(Pos2::new(x, rect.top() + 52.0), egui::Align2::LEFT_TOP, format!("{} · {}", word(&s.name), size(s.bytes.len())), FontId::proportional(12.0), look::muted());
                        }
                    }
                    // × in a dark disc, top right: drawn, not a font glyph.
                    let c = rect.right_top() + egui::vec2(-14.0, 14.0);
                    let x = ui.interact(Rect::from_center_size(c, Vec2::splat(22.0)), ui.id().with(("unstage", i)), Sense::click());
                    let p = ui.painter();
                    p.circle_filled(c, 10.0, Color32::from_black_alpha(if x.hovered() { 200 } else { 150 }));
                    let st = Stroke::new(1.6, Color32::WHITE);
                    p.line_segment([c + egui::vec2(-4.0, -4.0), c + egui::vec2(4.0, 4.0)], st);
                    p.line_segment([c + egui::vec2(4.0, -4.0), c + egui::vec2(-4.0, 4.0)], st);
                    if x.on_hover_text("Don't send this").clicked() {
                        drop = Some(i);
                    }
                }
            });
        });
        if let Some(i) = drop {
            self.staged.remove(i);
        }
        ui.add_space(6.0);
    }

    /// A file's message as WhatsApp shows one: the photo itself, a player,
    /// or the file's card - its time and read marks in the corner.
    pub fn bubble(&mut self, ui: &mut egui::Ui, net: &Net, m: &Message, lk: Look, off: i64) {
        let ctx = ui.ctx().clone();
        let k = kind(&m.body);
        let full = ui.available_width();
        let max = (full * 0.68).min(560.0);
        let (fg, bg, meta) = if m.mine { (look::on_accent(), look::accent(), look::on_accent().gamma_multiply(0.75)) } else { (look::text(), look::bubble(), look::muted()) };
        let got = self.fetch(net, m.id);
        let loaded = got.as_ref().and_then(|r| r.as_ref().ok()).cloned();
        let tex = match (k, &loaded) {
            (Kind::Photo, Some(g)) => self.texture(&ctx, m.id, g),
            _ => None,
        };
        let p = ui.painter();
        let who = lk.name.then(|| p.layout_no_wrap(m.who.clone(), FontId::proportional(13.0), look::tint(&m.who)));
        let name_h = who.as_ref().map_or(0.0, |g| g.size().y + 4.0);
        let w = match k {
            Kind::Photo => 280.0f32.min(max),
            _ => 300.0f32.min(max),
        };
        let body_h = match (k, &tex) {
            (Kind::Photo, Some(t)) => ((w - 8.0) * t.size_vec2().y / t.size_vec2().x.max(1.0)).clamp(90.0, 360.0),
            (Kind::Photo, None) => 200.0,
            _ => 50.0,
        };
        let foot_h = if k == Kind::Photo { 0.0 } else { 16.0 };
        let size = Vec2::new(w, 8.0 + name_h + body_h + foot_h + if k == Kind::Photo { 0.0 } else { 6.0 });
        let side = if lk.group { 56.0 } else { 18.0 };
        let (row, resp) = ui.allocate_exact_size(egui::vec2(full, size.y), Sense::click());
        let left = if m.mine { row.right() - 18.0 - size.x } else { row.left() + side };
        let rect = Rect::from_min_size(Pos2::new(left, row.top()), size);
        if lk.face {
            look::paint_avatar(ui, Pos2::new(row.left() + 18.0 + 15.0, rect.bottom() - 15.0), 30.0, &m.who, false, false);
        }
        let corners = match (lk.tail, m.mine) {
            (true, true) => CornerRadius { nw: 14, ne: 4, sw: 14, se: 14 },
            (true, false) => CornerRadius { nw: 4, ne: 14, sw: 14, se: 14 },
            _ => CornerRadius::same(14),
        };
        let p = ui.painter();
        if !m.mine {
            p.rect_filled(rect.translate(egui::vec2(0.0, 1.0)), corners, Color32::from_black_alpha(14));
        }
        p.rect_filled(rect, corners, bg);
        let mut y = rect.top() + 4.0;
        if let Some(g) = who {
            p.galley(Pos2::new(rect.left() + 10.0, y + 2.0), g, look::text());
            y += name_h;
        }
        let body = Rect::from_min_size(Pos2::new(rect.left() + 4.0, y), Vec2::new(w - 8.0, body_h));
        let time = look::clock_at(&m.at, off);
        let ticks = m.mine && lk.ticks;
        let hand = || ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        match k {
            Kind::Photo => {
                match (&tex, &got) {
                    (Some(t), _) => {
                        egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).corner_radius(11).fit_to_exact_size(body.size()).maintain_aspect_ratio(false).paint_at(ui, body);
                    }
                    (None, Some(Err(e))) => {
                        p.rect_filled(body, 11.0, Color32::from_black_alpha(30));
                        p.text(body.center(), egui::Align2::CENTER_CENTER, format!("✕ {}", short(e)), FontId::proportional(12.5), fg);
                    }
                    (None, _) => {
                        p.rect_filled(body, 11.0, Color32::from_black_alpha(30));
                        icons::paint(p, Rect::from_center_size(body.center() - egui::vec2(0.0, 10.0), Vec2::splat(30.0)), Glyph::Image, fg);
                        p.text(body.center() + egui::vec2(0.0, 18.0), egui::Align2::CENTER_CENTER, "Photo · loading", FontId::proportional(12.5), fg);
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    }
                }
                // The time on the photo, white on a dark pill: readable on any picture.
                let g = p.layout_no_wrap(time.clone(), FontId::proportional(11.0), Color32::WHITE);
                let pill_w = g.size().x + if ticks { 30.0 } else { 14.0 };
                let pill = Rect::from_min_size(body.right_bottom() - egui::vec2(pill_w + 6.0, g.size().y + 10.0), Vec2::new(pill_w, g.size().y + 4.0));
                p.rect_filled(pill, 8.0, Color32::from_black_alpha(120));
                let th = g.size().y;
                p.galley(pill.min + egui::vec2(7.0, 2.0), g, Color32::WHITE);
                if ticks {
                    paint_ticks(p, Pos2::new(pill.right() - 20.0, pill.top() + 2.0 + th / 2.0), m.read, Color32::WHITE);
                }
                if resp.hovered() && tex.is_some() {
                    hand();
                }
                if resp.clicked() && tex.is_some() {
                    self.view = Some(m.id);
                }
            }
            Kind::Voice | Kind::Audio => {
                let mine_now = self.playing.filter(|(id, _)| *id == m.id);
                let on = mine_now.is_some_and(|(_, paused)| !paused);
                let c = Pos2::new(body.left() + 22.0, body.center().y);
                let (btn_bg, btn_fg) = if m.mine { (look::on_accent(), look::accent()) } else { (look::accent(), look::on_accent()) };
                p.circle_filled(c, 19.0, btn_bg);
                if on {
                    for dx in [-4.0, 4.0] {
                        p.rect_filled(Rect::from_center_size(c + egui::vec2(dx, 0.0), Vec2::new(4.0, 13.0)), 1.0, btn_fg);
                    }
                } else {
                    p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(-5.0, -8.0), c + egui::vec2(9.0, 0.0), c + egui::vec2(-5.0, 8.0)], btn_fg, Stroke::NONE));
                }
                let btn = ui.interact(Rect::from_center_size(c, Vec2::splat(40.0)), ui.id().with(("chat-play", m.id)), Sense::click());
                let x0 = body.left() + 52.0;
                let x1 = body.right() - 8.0;
                let bar_y = body.top() + 18.0;
                let frac = if mine_now.is_some() { js::progress() } else { 0.0 };
                p.line_segment([Pos2::new(x0, bar_y), Pos2::new(x1, bar_y)], Stroke::new(3.0, meta.gamma_multiply(0.45)));
                p.line_segment([Pos2::new(x0, bar_y), Pos2::new(x0 + (x1 - x0) * frac, bar_y)], Stroke::new(3.0, fg));
                p.circle_filled(Pos2::new(x0 + (x1 - x0) * frac, bar_y), 6.0, fg);
                let label = match mine_now {
                    Some(_) => js::clock(),
                    None if k == Kind::Voice => "Voice message".to_owned(),
                    None => m.body.clone(),
                };
                p.galley(Pos2::new(x0, bar_y + 10.0), p.layout_job(look::one_line(&label, 12.5, meta, x1 - x0 - 70.0)), meta);
                if btn.hovered() {
                    hand();
                }
                let btn = btn.on_hover_text(if !js::can_play() { "open it with this computer's player" } else if on { "pause" } else { "play" });
                if btn.clicked() {
                    match mine_now {
                        Some((_, false)) => {
                            js::call("pause");
                            self.playing = Some((m.id, true));
                        }
                        Some((_, true)) => {
                            js::call("resume");
                            self.playing = Some((m.id, false));
                        }
                        None => self.act(&ctx, net, m.id, Act::Play),
                    }
                }
            }
            Kind::Video | Kind::Document => {
                let tile = Rect::from_min_size(Pos2::new(body.left() + 4.0, body.top() + 3.0), Vec2::splat(44.0));
                p.rect_filled(tile, 10.0, if m.mine { Color32::from_black_alpha(40) } else { look::accent_soft() });
                icons::paint(p, tile.shrink(10.0), glyph(k), if m.mine { fg } else { look::accent() });
                let x = tile.right() + 10.0;
                let dl = Rect::from_center_size(Pos2::new(body.right() - 18.0, tile.center().y), Vec2::splat(30.0));
                p.galley(Pos2::new(x, body.top() + 6.0), p.layout_job(look::one_line(&m.body, 14.5, fg, dl.left() - x - 6.0)), fg);
                let what = match (k, &got) {
                    (_, Some(Err(e))) => format!("✕ {}", short(e)),
                    (Kind::Video, _) => "Video · tap to play".to_owned(),
                    _ => format!("{} · tap to open", word(&m.body)),
                };
                p.text(Pos2::new(x, body.top() + 28.0), egui::Align2::LEFT_TOP, what, FontId::proportional(12.0), meta);
                let save = ui.interact(dl, ui.id().with(("chat-save", m.id)), Sense::click());
                let p = ui.painter();
                if save.hovered() {
                    p.circle_filled(dl.center(), 15.0, Color32::from_black_alpha(30));
                    hand();
                }
                icons::paint(p, dl.shrink(6.0), Glyph::Download, fg);
                if save.on_hover_text("save it on this device").clicked() {
                    self.act(&ctx, net, m.id, Act::Save);
                } else if resp.clicked() {
                    self.act(&ctx, net, m.id, Act::Open);
                }
                if resp.hovered() {
                    hand();
                }
            }
        }
        if k != Kind::Photo {
            let p = ui.painter();
            let g = p.layout_no_wrap(time, FontId::proportional(11.0), meta);
            let stamp_w = g.size().x + if ticks { 20.0 } else { 0.0 };
            let ty = rect.bottom() - 6.0 - g.size().y;
            let th = g.size().y;
            p.galley(Pos2::new(rect.right() - 10.0 - stamp_w, ty), g, meta);
            if ticks {
                paint_ticks(p, Pos2::new(rect.right() - 10.0 - 16.0, ty + th / 2.0), m.read, if m.read { look::on_accent() } else { meta });
            }
        }
        resp.context_menu(|ui| {
            if k == Kind::Photo && tex.is_some() && ui.button("View").clicked() {
                self.view = Some(m.id);
                ui.close();
            }
            if ui.button("Open").clicked() {
                self.act(&ctx, net, m.id, Act::Open);
                ui.close();
            }
            if ui.button("Save…").clicked() {
                self.act(&ctx, net, m.id, Act::Save);
                ui.close();
            }
            if ui.button("Copy name").clicked() {
                ctx.copy_text(m.body.clone());
                ui.close();
            }
        });
    }

    /// The photo open full size over everything: Save and Close at the top;
    /// a click outside it or Esc closes it.
    pub fn viewer(&mut self, ctx: &egui::Context, net: &Net) {
        let Some(id) = self.view else { return };
        let Some(Ok(g)) = self.got.get(&id).and_then(|s| s.lock().unwrap().clone()) else {
            self.view = None;
            return;
        };
        let Some(t) = self.texture(ctx, id, &g) else {
            self.view = None;
            return;
        };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.view = None;
            return;
        }
        let screen = ctx.content_rect();
        let mut close = false;
        let mut save = false;
        let area = egui::Area::new(egui::Id::new("chat-photo-view")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (all, back) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter();
            p.rect_filled(all, 0.0, Color32::from_black_alpha(225));
            let room = all.shrink2(egui::vec2(24.0, 64.0));
            let r = Rect::from_center_size(room.center(), fit(t.size_vec2(), room.size()));
            egui::Image::from_texture(egui::load::SizedTexture::from_handle(&t)).paint_at(ui, r);
            let p = ui.painter();
            p.text(all.left_top() + egui::vec2(20.0, 24.0), egui::Align2::LEFT_CENTER, &g.name, FontId::proportional(15.0), Color32::WHITE);
            ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(all.right_top() + egui::vec2(-240.0, 8.0), all.right_top() + egui::vec2(-12.0, 40.0))), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(egui::Button::new(RichText::new("Close").size(14.0).color(Color32::WHITE)).fill(Color32::from_white_alpha(30))).clicked();
                    save = ui.add(egui::Button::new(RichText::new("Save").size(14.0).color(Color32::WHITE)).fill(Color32::from_white_alpha(30))).clicked();
                });
            });
            if back.clicked() && !r.contains(back.interact_pointer_pos().unwrap_or(r.center())) {
                close = true;
            }
        });
        ctx.move_to_top(area.response.layer_id);
        if save {
            self.run(ctx, net, id, &g, Act::Save);
        }
        if close {
            self.view = None;
        }
    }
}

fn glyph(k: Kind) -> Glyph {
    match k {
        Kind::Photo => Glyph::Image,
        Kind::Video => Glyph::Play,
        Kind::Voice | Kind::Audio => Glyph::Play,
        Kind::Document => Glyph::File,
    }
}

/// `inner` scaled to fit `room`, keeping its shape.
fn fit(inner: Vec2, room: Vec2) -> Vec2 {
    let s = (room.x / inner.x.max(1.0)).min(room.y / inner.y.max(1.0)).min(1.0);
    inner * s
}

fn size(n: usize) -> String {
    match n {
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn short(e: &str) -> String {
    let e = e.trim_start_matches(|c: char| c.is_ascii_digit()).trim();
    if e.chars().count() > 40 {
        format!("{}…", e.chars().take(39).collect::<String>())
    } else {
        e.to_owned()
    }
}

fn from_data_url(u: &str) -> Option<Vec<u8>> {
    crate::api::b64_decode(u.split_once(";base64,").map_or(u, |(_, b)| b))
}

/// A recording's extension, from its data URL's type (as voice.rs names the agent's).
fn clip_ext(data_url: &str) -> &'static str {
    match data_url.split(';').next().unwrap_or("").trim_start_matches("data:") {
        m if m.contains("mp4") || m.contains("m4a") => "m4a",
        m if m.contains("ogg") => "ogg",
        m if m.contains("wav") => "wav",
        _ => "webm",
    }
}

/// The page's recorder and player (web/index.html `coveMic`, `covePlay`).
/// The desktop app has neither: no voice messages to record there, and
/// what would play opens in the system's player.
#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::{JsCast, JsValue};

    fn obj(name: &str) -> Option<JsValue> {
        let w = web_sys::window()?;
        let o = js_sys::Reflect::get(&w, &name.into()).ok()?;
        (!o.is_undefined() && !o.is_null()).then_some(o)
    }

    fn call_on(o: &str, f: &str, args: &[&str]) -> Option<JsValue> {
        let o = obj(o)?;
        let func: js_sys::Function = js_sys::Reflect::get(&o, &f.into()).ok()?.dyn_into().ok()?;
        match args {
            [] => func.call0(&o).ok(),
            [a] => func.call1(&o, &(*a).into()).ok(),
            [a, b, ..] => func.call2(&o, &(*a).into(), &(*b).into()).ok(),
        }
    }

    pub fn can_record() -> bool {
        obj("coveMic").is_some()
            && web_sys::window()
                .and_then(|w| js_sys::Reflect::get(&w, &"navigator".into()).ok())
                .and_then(|n| js_sys::Reflect::get(&n, &"mediaDevices".into()).ok())
                .is_some_and(|d| !d.is_undefined())
    }
    pub fn mic(f: &str) -> bool {
        call_on("coveMic", f, &[]).is_some()
    }
    pub fn mic_take() -> Option<String> {
        call_on("coveMic", "take", &[])?.as_string()
    }
    pub fn can_play() -> bool {
        obj("covePlay").is_some()
    }
    pub fn play(b64: &str, mime: &str) {
        let _ = call_on("covePlay", "play", &[b64, mime]);
    }
    pub fn call(f: &str) {
        let _ = call_on("covePlay", f, &[]);
    }
    pub fn progress() -> f32 {
        call_on("covePlay", "progress", &[]).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32
    }
    pub fn ended() -> bool {
        call_on("covePlay", "ended", &[]).and_then(|v| v.as_bool()).unwrap_or(true)
    }
    pub fn clock() -> String {
        call_on("covePlay", "clock", &[]).and_then(|v| v.as_string()).unwrap_or_default()
    }
    /// Now, as a file name's stamp: 20261213-213005.
    pub fn stamp() -> String {
        let iso: String = js_sys::Date::new_0().to_iso_string().into();
        iso.chars().filter(|c| c.is_ascii_digit()).take(14).enumerate().flat_map(|(i, c)| if i == 8 { vec!['-', c] } else { vec![c] }).collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod js {
    pub fn can_record() -> bool {
        false
    }
    pub fn mic(_: &str) -> bool {
        false
    }
    pub fn mic_take() -> Option<String> {
        None
    }
    pub fn can_play() -> bool {
        false
    }
    pub fn play(_: &str, _: &str) {}
    pub fn call(_: &str) {}
    pub fn progress() -> f32 {
        0.0
    }
    pub fn ended() -> bool {
        true
    }
    pub fn clock() -> String {
        String::new()
    }
    pub fn stamp() -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_name() {
        assert_eq!(kind("IMG_0042.JPG"), Kind::Photo);
        assert_eq!(kind("voice-20261213-213005.webm"), Kind::Voice);
        assert_eq!(kind("voice-20261213-213005.m4a"), Kind::Voice);
        assert_eq!(kind("clip.webm"), Kind::Video);
        assert_eq!(kind("song.mp3"), Kind::Audio);
        assert_eq!(kind("report.pdf"), Kind::Document);
        assert_eq!(kind("README"), Kind::Document);
        assert_eq!(word("report.pdf"), "PDF document");
        assert_eq!(mime("voice-1.webm"), "audio/webm");
        assert_eq!(mime("clip.webm"), "video/webm");
    }

    #[test]
    fn a_page_that_could_run_never_opens_as_one() {
        for n in ["evil.html", "x.htm", "pic.svg", "a.xml", "s.js", "p.xhtml"] {
            assert_eq!(mime(n), "application/octet-stream", "{n}");
        }
    }

    #[test]
    fn sizes_clocks_and_recordings_read_plainly() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(3 << 10), "3 KB");
        assert_eq!(size(5 << 20), "5.0 MB");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clip_ext("data:audio/mp4;base64,AAA"), "m4a");
        assert_eq!(clip_ext("data:audio/webm;codecs=opus;base64,AAA"), "webm");
        assert_eq!(fit(Vec2::new(4000.0, 3000.0), Vec2::new(400.0, 400.0)), Vec2::new(400.0, 300.0));
    }
}
