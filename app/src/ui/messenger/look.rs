//! How Messages looks: Cove's palette (ui/kit/theme.rs) dressed as a
//! messenger (WhatsApp Web, Instagram's Messages: avatars, bubbles, chips),
//! and times shown in the reader's own zone.
//!
//! Every colour is a role read from the palette in effect, so switching the
//! look in the rail (or Cove naming one, `?theme=`) restyles everything.

use eframe::egui::{self, text::LayoutJob, Align2, Color32, FontId, Frame, Margin, Pos2, Rect, Response, Sense, Stroke, TextFormat, Ui, Vec2};

use crate::ui::kit::theme::{pal, rgb};

/// A pane: the chat list, headers, cards.
pub fn pane() -> Color32 {
    rgb(pal().bg)
}
/// Behind the panes: a conversation, the People / Referrals / Requests pages.
pub fn canvas() -> Color32 {
    rgb(pal().ground)
}
pub fn rail() -> Color32 {
    rgb(pal().surface)
}
/// Hairlines.
pub fn line() -> Color32 {
    rgb(pal().moss)
}
pub fn hover() -> Color32 {
    rgb(pal().surface)
}
pub fn picked() -> Color32 {
    rgb(pal().surface_hi)
}
/// Their side of a conversation, raised off the canvas.
pub fn bubble() -> Color32 {
    rgb(pal().surface_hi)
}
pub fn text() -> Color32 {
    rgb(pal().text)
}
pub fn muted() -> Color32 {
    rgb(pal().muted)
}
/// The one accent: mine, links, the primary button.
pub fn accent() -> Color32 {
    rgb(pal().primary)
}
/// The accent washed into a pane: picked chips, invitations.
pub fn accent_soft() -> Color32 {
    mix(pane(), accent(), if pal().light { 0.14 } else { 0.22 })
}
/// What is written on the accent: Cove's rule, the ground on dark looks.
pub fn on_accent() -> Color32 {
    if pal().light { rgb(pal().surface_hi) } else { rgb(pal().ground) }
}
pub fn live() -> Color32 {
    rgb(pal().ok)
}
pub fn bad() -> Color32 {
    rgb(pal().alt)
}
pub fn warn() -> Color32 {
    rgb(pal().warn)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}


/// A soft colour fixed by the name, so a person keeps theirs everywhere.
pub fn tint(who: &str) -> Color32 {
    const T: [Color32; 8] = [
        Color32::from_rgb(0x6b, 0x8a, 0xfd),
        Color32::from_rgb(0xf0, 0x7c, 0x82),
        Color32::from_rgb(0x4c, 0xb8, 0x9a),
        Color32::from_rgb(0xf3, 0xa2, 0x4b),
        Color32::from_rgb(0xa3, 0x7c, 0xf0),
        Color32::from_rgb(0x3d, 0xae, 0xd1),
        Color32::from_rgb(0xe0, 0x6f, 0xb8),
        Color32::from_rgb(0x7f, 0x9c, 0x4a),
    ];
    let h = who.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    T[(h % T.len() as u32) as usize]
}

pub fn initials(who: &str) -> String {
    let w: Vec<&str> = who.trim_start_matches('#').split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    match w.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [a, b, ..] => format!("{}{}", a.chars().next().unwrap_or('?'), b.chars().next().unwrap_or('?')).to_uppercase(),
    }
}

/// `who`'s picture in a circle of diameter `d` at `center`, or their initials
/// in a colour of their own; a green dot when live.
pub fn paint_avatar(ui: &Ui, center: Pos2, d: f32, who: &str, live: bool, group: bool) {
    let p = ui.painter();
    match if group { None } else { super::pictures::of(ui.ctx(), who) } {
        Some(pic) => {
            let r = Rect::from_center_size(center, Vec2::splat(d));
            egui::Image::from_texture((pic, r.size())).corner_radius((d / 2.0).round() as u8).paint_at(ui, r);
        }
        None => {
            p.circle_filled(center, d / 2.0, tint(who));
            let label = if group { "#".to_owned() } else { initials(who) };
            p.text(center, Align2::CENTER_CENTER, label, FontId::proportional(d * 0.38), Color32::WHITE);
        }
    }
    if live {
        let c = center + Vec2::splat(d * 0.35);
        p.circle_filled(c, d * 0.14, pane());
        p.circle_filled(c, d * 0.10, self::live());
    }
}

pub fn avatar(ui: &mut Ui, who: &str, d: f32, live: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(d), Sense::hover());
    paint_avatar(ui, rect.center(), d, who, live, false);
    r
}

/// One line of text cut with … to fit `width`.
pub fn one_line(text: &str, size: f32, color: Color32, width: f32) -> LayoutJob {
    let first = text.lines().next().unwrap_or("");
    let mut job = LayoutJob::single_section(first.to_owned(), TextFormat { font_id: FontId::proportional(size), color, ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    job
}

/// A round count, as unread badges are.
pub fn paint_badge(ui: &Ui, center: Pos2, n: i64, fill: Color32) {
    let s = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let w = 20.0f32.max(9.0 * s.len() as f32 + 10.0);
    let r = Rect::from_center_size(center, egui::vec2(w, 20.0));
    ui.painter().rect_filled(r, 10.0, fill);
    ui.painter().text(center, Align2::CENTER_CENTER, s, FontId::proportional(12.0), Color32::WHITE);
}

/// A filter chip; true when clicked.
pub fn chip(ui: &mut Ui, on: bool, text: &str) -> bool {
    let (fill, color, stroke) = if on { (accent_soft(), accent(), Stroke::NONE) } else { (pane(), muted(), Stroke::new(1.0, line())) };
    ui.add(egui::Button::new(egui::RichText::new(text).color(color).size(14.0)).fill(fill).stroke(stroke).corner_radius(16.0)).clicked()
}

/// A filled pill button; true when clicked.
pub fn primary(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).color(on_accent()).size(14.5)).fill(accent()).corner_radius(18.0)).clicked()
}

/// A quiet pill button; true when clicked.
pub fn quiet(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).color(self::text()).size(14.5)).fill(canvas()).corner_radius(18.0)).clicked()
}

/// The rounded search field with a magnifier: grey on white, white on the canvas.
pub fn search(ui: &mut Ui, text: &mut String, hint: &str, on_canvas: bool) -> Response {
    Frame::new()
        .fill(if on_canvas { pane() } else { canvas() })
        .stroke(if on_canvas { Stroke::new(1.0, line()) } else { Stroke::NONE })
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("⚲").color(muted()).size(13.0));
                ui.add(egui::TextEdit::singleline(text).hint_text(hint).frame(egui::Frame::NONE).margin(0.0).desired_width(ui.available_width()))
            })
            .inner
        })
        .inner
}

/// A white card with a hairline border.
pub fn card() -> Frame {
    Frame::new().fill(pane()).stroke(Stroke::new(1.0, line())).corner_radius(12.0).inner_margin(Margin::same(16))
}

/// Draw `f` in a column at most `max` wide, centred.
/// Messages is drawn for a phone: tabs on top, tighter margins, big buttons.
pub fn narrow(ui: &Ui) -> bool {
    ui.available_width() < 600.0
}

pub fn column<R>(ui: &mut Ui, max: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width().min(max);
    let pad = ((ui.available_width() - w) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(w);
            f(ui)
        })
        .inner
    })
    .inner
}

// ── Time ─────────────────────────────────────────────────────────────────────
// The server sends UTC as "YYYY-MM-DD HH:MM"; the reader sees their own zone.

/// Minutes east of UTC where the page runs.
#[cfg(target_arch = "wasm32")]
pub fn offset_minutes() -> i64 {
    -(js_sys::Date::new_0().get_timezone_offset() as i64)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn offset_minutes() -> i64 {
    0
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// "YYYY-MM-DD HH:MM" (UTC) -> minutes since the epoch, shifted by `off`.
fn minutes(at: &str, off: i64) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| at.get(r)?.parse::<i64>().ok();
    let days = days_from_civil(n(0..4)?, n(5..7)?, n(8..10)?);
    Some(days * 1440 + n(11..13)? * 60 + n(14..16)? + off)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// "5:46 PM"
pub fn clock_at(at: &str, off: i64) -> String {
    let Some(m) = minutes(at, off) else { return String::new() };
    let (h, mi) = (m.rem_euclid(1440) / 60, m.rem_euclid(60));
    format!("{}:{mi:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// The day an instant falls on, as a label relative to `now`:
/// Today, Yesterday, a weekday this week, else "Dec 1" or "Dec 1, 2025".
pub fn day_at(at: &str, now: &str, off: i64) -> String {
    let (Some(a), Some(n)) = (minutes(at, off), minutes(now, off)) else { return String::new() };
    let (da, dn) = (a.div_euclid(1440), n.div_euclid(1440));
    let (y, m, d) = civil_from_days(da);
    match dn - da {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => WEEKDAYS[(da + 4).rem_euclid(7) as usize].into(),
        _ if civil_from_days(dn).0 == y => format!("{} {d}", MONTHS[(m - 1) as usize]),
        _ => format!("{} {d}, {y}", MONTHS[(m - 1) as usize]),
    }
}

/// The time in a chat list: the clock today, else the day.
pub fn when_at(at: &str, now: &str, off: i64) -> String {
    match day_at(at, now, off) {
        d if d == "Today" => clock_at(at, off),
        d => d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for d in [-1000, 0, 1, 20423, 30000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    #[test]
    fn times_read_in_the_readers_zone() {
        // 02:30 UTC on Dec 2 is 7:30 PM on Dec 1 in Colorado (UTC-7).
        assert_eq!(clock_at("2026-12-02 02:30", -420), "7:30 PM");
        assert_eq!(day_at("2026-12-02 02:30", "2026-12-02 03:00", -420), "Today");
        assert_eq!(day_at("2026-12-01 02:30", "2026-12-02 03:00", -420), "Yesterday");
        assert_eq!(day_at("2026-11-27 12:00", "2026-12-02 03:00", 0), "Friday");
        assert_eq!(day_at("2026-10-01 12:00", "2026-12-02 03:00", 0), "Oct 1");
        assert_eq!(day_at("2025-10-01 12:00", "2026-12-02 03:00", 0), "Oct 1, 2025");
        assert_eq!(when_at("2026-12-02 00:05", "2026-12-02 03:00", 0), "12:05 AM");
        assert_eq!(clock_at("junk", 0), "");
    }

    #[test]
    fn initials_from_names() {
        assert_eq!(initials("drennanfreddy"), "DR");
        assert_eq!(initials("Ada Lovelace"), "AL");
        assert_eq!(initials("#"), "?");
    }
}
