//! ndexr Regolith, drawn natively: the palette, type and shape of
//! Inlet 0012's `ndexr_regolith.rstheme` (operator, 2026-10-13: "sleek,
//! modern, we like regolith os"), so cove.ndexr.io and inlet.ndexr.io are one
//! look. Flat charcoal panes tiled on a darker ground with i3-style gaps,
//! square corners, one teal accent and an amber focus mark; Inter for the
//! interface, JetBrains Mono for code.
//!
//! The chrome is RStudio's, at RStudio's density: a pane is a bordered box
//! whose first row is its tab strip, then an optional toolbar row, then the
//! content (`pane`, `strip`, `tab`, `tool`).

use eframe::egui::{self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Layout, Rect, Response, Sense, Stroke, TextStyle, UiBuilder};

// ── the palettes ──
// One table, every look Cove has: ndexr Regolith (Inlet 0012's
// ndexr_regolith.rstheme), ndexr Light (the site's warm paper,
// src/css/_light.scss), and well-loved editor themes beside them (operator,
// 2026-10-16: "hard to read code in light mode, review theme settings and add
// multiple beautiful themes as options"). Every code colour and the body text
// clear 4.5:1 against what they sit on - the dim text (muted, hush, comment)
// too, since 2026-10-18: hush was 3:1 and it carries the small labels, hard to
// read for anyone with weaker eyes (operator: "make sure that we have those
// [accessibility issues] covered"). Accents 3:1. `tests::text_contrast` holds
// every look to it; a published colour that fell short (Tokyo Night's and
// Nord's comments, Gruvbox's red) is nudged just enough to pass. The person picks one
// at first start (setup.rs) and under View > Theme.

#[derive(Clone, Copy)]
pub struct Palette {
    pub name: &'static str,
    /// Built on egui's light visuals; light looks get opaque panes.
    pub light: bool,
    pub ground: u32,
    pub bg: u32,
    pub surface: u32,
    pub surface_hi: u32,
    pub moss: u32,
    pub text: u32,
    pub text_strong: u32,
    pub muted: u32,
    pub hush: u32,
    pub primary: u32,
    pub amber: u32,
    pub ok: u32,
    pub warn: u32,
    pub net: u32,
    pub alt: u32,
    /// Code: what it sits on, and its colours.
    pub code: u32,
    pub keyword: u32,
    pub operator: u32,
    pub number: u32,
    pub function: u32,
    pub string: u32,
    pub comment: u32,
}

/// Index 0 is the default dark look and 5 the default light one
/// (setup.rs `ThemePref::palette`).
pub const PALETTES: &[Palette] = &[
    Palette { name: "ndexr Regolith", light: false, ground: 0x15171c, bg: 0x1d2027, surface: 0x191c22, surface_hi: 0x252932, moss: 0x2f343e, text: 0xd5dae3, text_strong: 0xeef1f5, muted: 0x98a0ae, hush: 0x8a909e, primary: 0x5ec4c0, amber: 0xe8a75d, ok: 0xa3c585, warn: 0xe8a75d, net: 0x7aa7e0, alt: 0xe5767a, code: 0x1a1d23, keyword: 0xb99ce0, operator: 0x5ec4c0, number: 0xe8a75d, function: 0x7aa7e0, string: 0xa3c585, comment: 0x8990a0 },
    Palette { name: "Tokyo Night", light: false, ground: 0x16161e, bg: 0x1a1b26, surface: 0x1f2335, surface_hi: 0x292e42, moss: 0x3b4261, text: 0xc0caf5, text_strong: 0xe3e8ff, muted: 0xa9b1d6, hush: 0x8c94bd, primary: 0x7aa2f7, amber: 0xe0af68, ok: 0x9ece6a, warn: 0xe0af68, net: 0x7dcfff, alt: 0xf7768e, code: 0x1a1b26, keyword: 0xbb9af7, operator: 0x89ddff, number: 0xff9e64, function: 0x7aa2f7, string: 0x9ece6a, comment: 0x8b94c1 },
    Palette { name: "Nord", light: false, ground: 0x242933, bg: 0x2e3440, surface: 0x2b303b, surface_hi: 0x3b4252, moss: 0x434c5e, text: 0xd8dee9, text_strong: 0xeceff4, muted: 0xb9c0cf, hush: 0xa5aec1, primary: 0x88c0d0, amber: 0xebcb8b, ok: 0xa3be8c, warn: 0xebcb8b, net: 0x81a1c1, alt: 0xd0757e, code: 0x2e3440, keyword: 0x81a1c1, operator: 0x8fbcbb, number: 0xb792b0, function: 0x88c0d0, string: 0xa3be8c, comment: 0xa4aec1 },
    Palette { name: "Catppuccin Mocha", light: false, ground: 0x11111b, bg: 0x1e1e2e, surface: 0x181825, surface_hi: 0x313244, moss: 0x45475a, text: 0xcdd6f4, text_strong: 0xeef1ff, muted: 0xa6adc8, hush: 0x949ab4, primary: 0x94e2d5, amber: 0xfab387, ok: 0xa6e3a1, warn: 0xf9e2af, net: 0x89b4fa, alt: 0xf38ba8, code: 0x1e1e2e, keyword: 0xcba6f7, operator: 0x89dceb, number: 0xfab387, function: 0x89b4fa, string: 0xa6e3a1, comment: 0x949ab3 },
    Palette { name: "Gruvbox Dark", light: false, ground: 0x1d2021, bg: 0x282828, surface: 0x232323, surface_hi: 0x3c3836, moss: 0x504945, text: 0xebdbb2, text_strong: 0xfbf1c7, muted: 0xc0b195, hush: 0xafa088, primary: 0x8ec07c, amber: 0xfabd2f, ok: 0xb8bb26, warn: 0xfe8019, net: 0x83a598, alt: 0xfb4934, code: 0x282828, keyword: 0xfb5d4a, operator: 0x8ec07c, number: 0xd3869b, function: 0xfabd2f, string: 0xb8bb26, comment: 0xafa089 },
    Palette { name: "ndexr Light", light: true, ground: 0xe9e3d6, bg: 0xfdfbf6, surface: 0xf3eee4, surface_hi: 0xffffff, moss: 0xe0d8c7, text: 0x1c1f2b, text_strong: 0x0f1220, muted: 0x4f5567, hush: 0x606576, primary: 0x1a716d, amber: 0xa45f0c, ok: 0x27783f, warn: 0xa45f0c, net: 0x335f96, alt: 0xb73434, code: 0xfdfbf6, keyword: 0x6b3fa8, operator: 0x17706c, number: 0x965009, function: 0x275a9c, string: 0x36702a, comment: 0x606575 },
    Palette { name: "GitHub Light", light: true, ground: 0xeaeef2, bg: 0xffffff, surface: 0xf6f8fa, surface_hi: 0xffffff, moss: 0xd0d7de, text: 0x1f2328, text_strong: 0x010409, muted: 0x565f69, hush: 0x646c75, primary: 0x0969da, amber: 0x9a6700, ok: 0x1a7f37, warn: 0x9a6700, net: 0x0969da, alt: 0xcf222e, code: 0xffffff, keyword: 0xcf222e, operator: 0x0550ae, number: 0x0550ae, function: 0x8250df, string: 0x0a3069, comment: 0x646c75 },
    Palette { name: "Catppuccin Latte", light: true, ground: 0xdce0e8, bg: 0xeff1f5, surface: 0xe6e9ef, surface_hi: 0xffffff, moss: 0xccd0da, text: 0x4c4f69, text_strong: 0x2c2f45, muted: 0x52556e, hush: 0x5f627a, primary: 0x1e66f5, amber: 0xb85a0a, ok: 0x2e7d1e, warn: 0xa55400, net: 0x1b6fa3, alt: 0xc8102f, code: 0xeff1f5, keyword: 0x7d2fe0, operator: 0x0f767c, number: 0xb54c08, function: 0x1e5fe6, string: 0x2e7d1e, comment: 0x5f6279 },
    // Operator, 2026-10-26: "change the theme to hawaiian". Night over the
    // lagoon: deep Pacific blue panes, sand-coloured text, a turquoise accent,
    // sunset orange, palm green and hibiscus pink.
    Palette { name: "Hawaiian", light: false, ground: 0x081826, bg: 0x0f2537, surface: 0x0c2031, surface_hi: 0x173349, moss: 0x23465f, text: 0xf3ebdc, text_strong: 0xfffaf0, muted: 0xcac1ae, hush: 0xb7ae9c, primary: 0x2fd3c4, amber: 0xffb347, ok: 0x84d87c, warn: 0xff9f43, net: 0x6cc4ff, alt: 0xff6f8e, code: 0x0e2335, keyword: 0xff94bc, operator: 0x2fd3c4, number: 0xffb347, function: 0x6cc4ff, string: 0x9fe28e, comment: 0xb3ab97 },
];

static CUR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The palette in effect.
pub fn pal() -> &'static Palette {
    &PALETTES[CUR.load(std::sync::atomic::Ordering::Relaxed).min(PALETTES.len() - 1)]
}

/// Which palette is in effect (an index into `PALETTES`).
pub fn current() -> usize {
    CUR.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a light palette is in effect.
pub fn is_light() -> bool {
    pal().light
}

pub const fn rgb(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

macro_rules! token {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        pub fn $name() -> Color32 {
            rgb(pal().$name)
        }
    };
}

token!(/// ground: the desktop behind the panes - menu bar, toolbar, the gaps.
    ground);
token!(/// pane: what a pane's content sits on.
    bg);
token!(/// Between the two: tab strips, hovered rows.
    surface);
token!(/// raised: menus, dialogs, buttons.
    surface_hi);
token!(/// line: hairlines.
    moss);
token!(/// text.
    text);
token!(text_strong);
token!(/// dim: secondary text.
    muted);
token!(/// mute: eyebrows, dividers, idle controls.
    hush);
token!(/// the one accent - links, focus, primary.
    primary);
// ── status accents ──
// ok, warn, amber and alt carry states (done, building, failed), and in every
// palette they were green, amber and red: the pair red-green colour vision
// cannot tell apart, the most common kind (operator, 2026-11-29: "im seriously
// color blind"). `Vision` swaps them for Okabe and Ito's colours, which differ
// in lightness as well as hue; every state also has a word or a shape beside
// its colour where it is shown.
/// the focus mark (the active tab, the cursor), and warnings.
pub fn amber() -> Color32 {
    vision_color(Role::Warn).unwrap_or_else(|| rgb(pal().amber))
}
pub fn ok() -> Color32 {
    vision_color(Role::Ok).unwrap_or_else(|| rgb(pal().ok))
}
/// A tab whose agent is at work: a dashed outline round the whole tab that
/// moves, in the strong text colour - a shape and motion the tab in front
/// never has (its mark is a solid bar at one edge and its fill). Operator,
/// 2026-12-07: a still wash "looks too much like its selected, it should
/// lightly pulse or glow and be an obviously different color"; then
/// 2026-12-16, of the amber glow that replaced it: "difficult to tell apart
/// but also kind of ugly". No hue carries it, so it reads the same to the
/// colour blind, and it sits on any site's icon without muddying it.
pub fn working_glow(ui: &egui::Ui, p: &egui::Painter, rect: egui::Rect, corners: egui::CornerRadius) {
    let t = ui.input(|i| i.time) as f32;
    let r = rect.shrink(1.5);
    // The outline as a closed path: each corner its own radius.
    let mut path: Vec<egui::Pos2> = Vec::with_capacity(32);
    let corner = |path: &mut Vec<egui::Pos2>, c: egui::Pos2, rad: f32, from: f32| {
        for k in 0..=4 {
            let a = (from + 90.0 * k as f32 / 4.0).to_radians();
            path.push(c + rad * egui::vec2(a.cos(), a.sin()));
        }
    };
    let rad = |v: u8| f32::from(v).min(r.width() / 2.0).min(r.height() / 2.0);
    let (nw, ne, se, sw) = (rad(corners.nw), rad(corners.ne), rad(corners.se), rad(corners.sw));
    corner(&mut path, r.left_top() + egui::vec2(nw, nw), nw, 180.0);
    corner(&mut path, r.right_top() + egui::vec2(-ne, ne), ne, 270.0);
    corner(&mut path, r.right_bottom() + egui::vec2(-se, -se), se, 0.0);
    corner(&mut path, r.left_bottom() + egui::vec2(sw, -sw), sw, 90.0);
    path.push(path[0]);
    // 5 on, 4 off, marching 12 px a second.
    let offset = (t * 12.0) % 9.0;
    p.extend(egui::Shape::dashed_line_with_offset(&path, egui::Stroke::new(1.5, text_strong().gamma_multiply(0.85)), &[5.0], &[4.0], offset));
    animate(ui.ctx());
}

/// How often a decorative animation - a glow, a pulsing dot, a spinner - asks
/// for the next frame. Every frame draws all of Cove again, the agent's whole
/// thread with it: at 50 ms a running agent cost 20 full frames a second for a
/// light, while the person's clicks waited behind them (operator, 2026-12-09:
/// "make sure ... we arent degredating the efficiency"). Text arriving from a
/// run still repaints at once; only the ornaments go at this pace.
pub const ANIM_FRAME: std::time::Duration = std::time::Duration::from_millis(250);

pub fn animate(ctx: &egui::Context) {
    ctx.request_repaint_after(ANIM_FRAME);
}
pub fn warn() -> Color32 {
    vision_color(Role::Warn).unwrap_or_else(|| rgb(pal().warn))
}
token!(net);
pub fn alt() -> Color32 {
    vision_color(Role::Bad).unwrap_or_else(|| rgb(pal().alt))
}

/// How the person sees colour: the state colours follow it (View › Colour
/// vision, kept with the layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Vision {
    #[default]
    Standard,
    /// Deuteranopia and protanopia: red and green alike.
    RedGreen,
    /// Tritanopia: blue and yellow alike.
    BlueYellow,
}

impl Vision {
    pub const ALL: [Vision; 3] = [Vision::Standard, Vision::RedGreen, Vision::BlueYellow];

    pub fn label(self) -> &'static str {
        match self {
            Vision::Standard => "Standard",
            Vision::RedGreen => "Red-green safe",
            Vision::BlueYellow => "Blue-yellow safe",
        }
    }
}

static VISION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn vision() -> Vision {
    match VISION.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Vision::RedGreen,
        2 => Vision::BlueYellow,
        _ => Vision::Standard,
    }
}

/// Put `v` in effect: the state colours, and the widgets that hold them.
pub fn set_vision(ctx: &egui::Context, v: Vision) {
    VISION.store(v as u8, std::sync::atomic::Ordering::Relaxed);
    set_palette(ctx, current());
}

#[derive(Clone, Copy)]
enum Role {
    Ok,
    Warn,
    Bad,
}

/// A state's colour for the vision in effect; None = the palette's own.
/// Okabe and Ito (2008): blue, yellow and vermillion for red-green, whose
/// lightness differs too; sky blue, reddish purple and vermillion for
/// blue-yellow. Darker shades on the light palettes, for contrast on white.
fn vision_color(r: Role) -> Option<Color32> {
    let light = is_light();
    let h = match (vision(), r) {
        (Vision::Standard, _) => return None,
        (Vision::RedGreen, Role::Ok) => if light { 0x0072b2 } else { 0x56b4e9 },
        (Vision::RedGreen, Role::Warn) => if light { 0x996600 } else { 0xf0e442 },
        // On white, vermillion and ochre read alike to a deuteranope (4 apart
        // in CIELAB, measured 2026-11-29); deep wine keeps all three 45+
        // apart for deuteranopes and protanopes, at 4.5:1 or more on white.
        (Vision::RedGreen, Role::Bad) => if light { 0x6d1a36 } else { 0xe66100 },
        (Vision::BlueYellow, Role::Ok) => if light { 0x00796b } else { 0x4fd1c5 },
        (Vision::BlueYellow, Role::Warn) => if light { 0xa0457a } else { 0xcc79a7 },
        (Vision::BlueYellow, Role::Bad) => if light { 0xc0392b } else { 0xff6b5b },
    };
    Some(rgb(h))
}

// ── the RStudio chrome, in those tokens ──
/// A pane's tab strip.
pub fn pane_hdr() -> Color32 {
    surface()
}
/// Pane borders and the rules under strips.
pub fn pane_brd() -> Color32 {
    moss()
}
/// Height of a pane's tab strip, and of its toolbar row.
pub const TAB_H: f32 = 26.0;
pub const TOOL_H: f32 = 28.0;

/// The corner of every control: a button, a field, a checkbox, a tab, a menu
/// row. One number (2026-12-23): buttons and fields were square, the bars'
/// controls 6, and menus 6, side by side in one pane. No rounder: a checkbox
/// takes it too, and at 5 an empty one looked like a radio button. Panes take
/// WIN_RADIUS, dialogs DIALOG_RADIUS.
pub const RADIUS: u8 = 4;
pub const DIALOG_RADIUS: u8 = 12;

/// The line round what can be pressed or typed in, seen at rest: without it
/// an empty checkbox and an empty field were a patch a shade off the pane.
pub fn edge() -> Color32 {
    muted().gamma_multiply(if is_light() { 0.55 } else { 0.42 })
}

/// A pane is a window over ndexr.io's night photograph (backdrop.rs): its
/// --wm-radius; the photo shows in the gaps between windows, not through them.
pub const WIN_RADIUS: u8 = 7;

/// Opaque (operator's review, 2026-11-14: "use an opaque, nearly
/// textureless surface behind text, code, and menus"): the photograph shows
/// in the gaps between windows and behind the Atlas, never through a pane.
pub fn win_alpha() -> f32 {
    1.0
}
/// The gap between windows (ndexr.io's --wm-gap).
pub const WIN_GAP: i8 = 7;

/// The display face: Inter SemiBold, for headlines and numbers.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/Inter-Regular.ttf"))[..]),
        ("inter-semibold", &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/Inter-SemiBold.ttf"))[..]),
        ("jetbrains-mono", &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/JetBrainsMono-Regular.ttf"))[..]),
        // The symbol blocks the UI draws with - arrows, box drawing, shapes,
        // dingbats, fullwidth forms - which neither Inter nor egui's fonts
        // fully have (operator, 2026-10-18: "we're missing icons": ＋ and ◐
        // were empty boxes). Subsets of DejaVu Sans and Noto Sans Symbols 2;
        // assets/fonts/README says how they were cut.
        ("symbols-dejavu", &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/DejaVuSans-symbols.ttf"))[..]),
        ("symbols-noto", &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/NotoSansSymbols2-symbols.ttf"))[..]),
    ] {
        f.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    // Ours first; egui's defaults stay behind as fallbacks (emoji), and the
    // symbol fonts last, so they only ever fill a gap.
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    f.families.entry(FontFamily::Monospace).or_default().insert(0, "jetbrains-mono".into());
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        let v = f.families.entry(fam).or_default();
        v.push("symbols-dejavu".into());
        v.push("symbols-noto".into());
    }
    let mut display = vec!["inter-semibold".to_owned()];
    display.extend(f.families[&FontFamily::Proportional].iter().skip(1).cloned());
    f.families.insert(FontFamily::Name("display".into()), display);
    f
}

/// Fonts and the default dark palette, at start; `set_palette` switches afterwards.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    set_palette(ctx, 0);
}

/// Put palette `i` (an index into `PALETTES`) in effect, for every widget and token.
pub fn set_palette(ctx: &egui::Context, i: usize) {
    CUR.store(i.min(PALETTES.len() - 1), std::sync::atomic::Ordering::Relaxed);
    let light = is_light();
    let mut style = (*ctx.global_style()).clone();
    let r = CornerRadius::same(RADIUS);
    let shade = if light { 40 } else { 140 };

    let v = &mut style.visuals;
    *v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.override_text_color = Some(text());
    v.panel_fill = ground();
    // Menus and dialogs a clear step above the panes, seen even out of the
    // corner of an eye (the review: "too many surfaces blend together").
    v.window_fill = lift(surface_hi(), if light { 0.0 } else { 0.05 });
    // Dialogs and floating windows rounded like the menus, with room inside
    // (operator, 2026-11-16: "windows need to be updated for cleaner more
    // organized visuals"): a square edge and a 6 px margin read as a pane
    // that had come loose.
    v.window_corner_radius = egui::CornerRadius::same(DIALOG_RADIUS);
    // Menus as a browser's: rounded, roomy (operator, 2026-11-14: "menus
    // should feel a bit like chrome, no more feeling like rstudio").
    v.menu_corner_radius = egui::CornerRadius::same(10);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(shade) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(shade / 4 * 3) };
    v.extreme_bg_color = ground();
    v.faint_bg_color = surface();
    v.code_bg_color = surface();
    v.hyperlink_color = primary();
    // A selected button (and selected text) in a clear tint, its label in
    // the strongest text colour: selection must read without telling hues
    // apart (operator, 2026-11-29: "i keep losing ... what tab i am on").
    v.selection.bg_fill = { let p = primary(); Color32::from_rgba_unmultiplied(p.r(), p.g(), p.b(), if light { 0x50 } else { 0x60 }) };
    v.selection.stroke = Stroke::new(1.0, text_strong());
    v.window_stroke = Stroke::new(1.0, moss());
    v.text_cursor.stroke = Stroke::new(2.0, amber());

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_fill = surface();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, moss());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, muted());
    v.widgets.inactive.bg_fill = surface_hi();
    v.widgets.inactive.weak_bg_fill = surface_hi();
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, text());
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, edge());
    let hot = lift(surface_hi(), if light { 0.0 } else { 0.08 });
    v.widgets.hovered.bg_fill = hot;
    v.widgets.hovered.weak_bg_fill = hot;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, primary());
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, text_strong());
    // Pressed: a step darker, its label in the strongest ink. This ink is also
    // what egui gives every `.strong()` label (Visuals::strong_text_color), so
    // it must read on a pane: it was the ground's own colour, on the accent,
    // and bold text without a colour of its own could not be seen, nor a
    // label while it was pressed (2026-12-23).
    v.widgets.active.bg_fill = moss();
    v.widgets.active.weak_bg_fill = moss();
    v.widgets.active.bg_stroke = Stroke::new(1.0, primary());
    v.widgets.active.fg_stroke = Stroke::new(1.0, text_strong());
    v.widgets.open.bg_fill = hot;
    v.widgets.open.weak_bg_fill = hot;
    v.widgets.open.bg_stroke = Stroke::new(1.0, primary());
    v.widgets.open.fg_stroke = Stroke::new(1.0, text_strong());

    style.text_styles = [
        (TextStyle::Heading, display(18.0)),
        (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();
    // RStudio's density: a toolbar row is 24 px, not a web form.
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    // The bars' own height (bar.rs metrics), so a button in a dialog, a field
    // and a control in a bar line up.
    style.spacing.interact_size.y = 24.0;
    style.spacing.menu_margin = egui::Margin::symmetric(6, 8);
    style.spacing.window_margin = egui::Margin::same(14);
    // Gentle motion: panels and collapsibles ease, they do not snap.
    style.animation_time = 0.18;
    // The splitters between windows grab across the whole gap, not egui's
    // 3 px sliver at its edge (operator, 2026-10-15: "it can be hard to access
    // the borders to click and move them around").
    style.interaction.resize_grab_radius_side = f32::from(WIN_GAP as u8);

    let theme = if light { egui::Theme::Light } else { egui::Theme::Dark };
    ctx.set_style_of(theme, style);
    ctx.set_theme(theme);
}

/// `c` moved `f` of the way toward the text colour: a surface lifted (on a
/// dark look, lighter).
pub fn lift(c: Color32, f: f32) -> Color32 {
    let t = text_strong();
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f).round() as u8;
    Color32::from_rgb(mix(c.r(), t.r()), mix(c.g(), t.g()), mix(c.b(), t.b()))
}

/// What a process is doing - one colour each, always with a mark and a word
/// (the operator's review, 2026-11-14: "define a strict semantic system ...
/// never rely on color alone"). Cyan: selected, focused, executing. Green:
/// running well, connected. Amber: needs attention, pending. Red: failed, or
/// an action that destroys. Slate: idle, stopped, disabled, informational.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Good,
    Attention,
    Failed,
    Idle,
}

impl State {
    pub fn color(self) -> Color32 {
        match self {
            State::Active => primary(),
            State::Good => ok(),
            State::Attention => amber(),
            State::Failed => alt(),
            State::Idle => hush(),
        }
    }
}

/// A state's mark (drawn: a ring turning while active, a filled dot when
/// good, a diamond for attention, a cross for failed, a hollow ring when idle)
/// and its word. Returns the label's response.
pub fn state_mark(ui: &mut egui::Ui, st: State, word: &str) -> Response {
    let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
    let (c, p) = (r.center(), ui.painter());
    let col = st.color();
    match st {
        State::Active => {
            let t = ui.input(|i| i.time) as f32;
            let pts: Vec<egui::Pos2> = (0..=18).map(|k| {
                let a = t * 4.0 + k as f32 / 18.0 * std::f32::consts::PI * 1.5;
                c + egui::vec2(a.cos(), a.sin()) * 5.0
            }).collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.0, col)));
            animate(ui.ctx());
        }
        State::Good => {
            p.circle_filled(c, 4.5, col);
        }
        State::Attention => {
            let d = 5.0;
            p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(0.0, -d), c + egui::vec2(d, 0.0), c + egui::vec2(0.0, d), c + egui::vec2(-d, 0.0)], col, Stroke::NONE));
        }
        State::Failed => {
            let d = 4.0;
            p.line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], Stroke::new(2.0, col));
            p.line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], Stroke::new(2.0, col));
        }
        State::Idle => {
            p.circle_stroke(c, 4.5, Stroke::new(1.5, col));
        }
    }
    ui.label(egui::RichText::new(word).size(12.5).color(if st == State::Idle { text() } else { col }))
}

/// A menu laid out as Chrome lays its menus (operator, 2026-11-14: "menus
/// should feel a bit like chrome, no more feeling like rstudio"): rows a
/// finger tall with room either side, a soft fill under the pointer instead
/// of an outline, shortcuts quiet at the right, and air around separators.
/// Call it first thing in a menu's closure; it changes that menu only.
pub fn chrome_menu(ui: &mut egui::Ui, min_width: f32) {
    // A command menu is narrow (the review: 280-340 px; it measured the old
    // one at 600 and its Help cascade another 270).
    let room = (ui.ctx().content_rect().width() - 16.0).max(200.0);
    ui.set_min_width(min_width.min(320.0).min(room));
    ui.set_max_width(320.0f32.min(room));
    let s = ui.style_mut();
    s.spacing.button_padding = egui::vec2(14.0, 7.0);
    s.spacing.interact_size.y = 30.0;
    s.spacing.item_spacing.y = 0.0;
    s.spacing.menu_spacing = 2.0;
    let w = &mut s.visuals.widgets;
    for st in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        st.corner_radius = egui::CornerRadius::same(RADIUS);
        st.bg_stroke = Stroke::NONE;
    }
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    let hover = lift(surface_hi(), if is_light() { 0.0 } else { 0.12 });
    let hover = if is_light() { surface() } else { hover };
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_fill = hover;
    w.hovered.fg_stroke = Stroke::new(1.0, text_strong());
    w.open.weak_bg_fill = hover;
    w.active.weak_bg_fill = moss();
    w.active.fg_stroke = Stroke::new(1.0, text_strong());
    s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, moss());
}

/// A list of things to press in a panel: rows across it, drawn as a menu's
/// are - no box round each, a soft fill under the pointer.
pub fn rows<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let w = ui.available_width();
        chrome_menu(ui, w);
        ui.set_max_width(w);
        ui.spacing_mut().button_padding.x = 8.0;
        ui.with_layout(Layout::top_down_justified(Align::Min), add).inner
    })
    .inner
}

/// A separator with Chrome's breathing room.
/// A section of a menu, opening beside it the way an IDE's menus do
/// (operator, 2026-11-18: "hover over options shows highlight and auto open
/// the menu like normal menubar ide" - the in-place dropdowns before this
/// closed the whole menu on every click). Hover opens it at a desk, a tap on a
/// phone, and neither closes the menu. Its state - the theme in use, R · busy -
/// stands on the right before the arrow, in the same ink. `keep_open`: a
/// click inside does not close it either (Theme: try one, then another).
pub fn menu_fold<R>(ui: &mut egui::Ui, title: &str, state: &str, keep_open: bool, body: impl FnOnce(&mut egui::Ui) -> R) {
    use egui::containers::menu::{MenuConfig, SubMenuButton};
    let arrow = SubMenuButton::RIGHT_ARROW;
    let right = if state.is_empty() {
        arrow.to_owned()
    } else {
        let state: String = if state.chars().count() > 22 { state.chars().take(21).chain(['…']).collect() } else { state.to_owned() };
        format!("{state}   {arrow}")
    };
    let mut sub = SubMenuButton::from_button(egui::Button::new(title).right_text(right));
    if keep_open {
        sub = sub.config(MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside));
    }
    sub.ui(ui, |ui| {
        chrome_menu(ui, 240.0);
        body(ui)
    });
}

/// A theme in the menu's Theme dropdown: a chip in the look's own colours
/// (its ground, pane, keyword and string), its name, and a tick when it is
/// the one in use. Clicked = picked.
pub fn theme_row(ui: &mut egui::Ui, name: &str, pl: &Palette, picked: bool, tall: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), if tall { 38.0 } else { 30.0 }), egui::Sense::click());
    let p = ui.painter();
    if picked || resp.hovered() {
        p.rect_filled(r, 6.0, if picked { primary().gamma_multiply(0.18) } else { surface() });
    }
    let chip = egui::Rect::from_min_size(r.left_center() + egui::vec2(14.0, -8.0), egui::vec2(30.0, 16.0));
    p.rect(chip, 4.0, rgb(pl.ground), Stroke::new(1.0, rgb(pl.moss)), egui::StrokeKind::Inside);
    p.rect_filled(egui::Rect::from_min_max(chip.center_top() + egui::vec2(0.0, 3.0), chip.right_bottom() - egui::vec2(3.0, 3.0)), 2.0, rgb(pl.code));
    p.circle_filled(chip.left_center() + egui::vec2(6.0, 0.0), 3.0, rgb(pl.keyword));
    p.circle_filled(chip.left_center() + egui::vec2(12.5, 0.0), 3.0, rgb(pl.string));
    p.text(chip.right_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), if picked { text_strong() } else { text() });
    if picked {
        // A drawn tick: the font's ✓ is not one every build carries.
        let c = r.right_center() - egui::vec2(20.0, 0.0);
        p.line(vec![c + egui::vec2(-5.0, 0.0), c + egui::vec2(-1.5, 3.5), c + egui::vec2(5.0, -4.0)], Stroke::new(2.0, primary()));
    }
    resp.clicked()
}

/// Text a person can select, scroll and copy: a read-only text box - drag,
/// Shift-click, Ctrl+A then Ctrl+C - for logs and job output (operator,
/// 2026-11-19: "unable to select and scroll up or select all within one of
/// those boxes"). A column of labels selected one line at a time and had no
/// select-all. `job` carries its colours; `wrap` false keeps long lines
/// whole, for a horizontal scroll.
pub fn selectable_job(ui: &mut egui::Ui, job: egui::text::LayoutJob, wrap: bool) -> egui::Response {
    let text = job.text.clone();
    let mut layouter = move |ui: &egui::Ui, _t: &dyn egui::TextBuffer, w: f32| {
        let mut j = job.clone();
        j.wrap.max_width = if wrap { w } else { f32::INFINITY };
        ui.fonts_mut(|f| f.layout_job(j))
    };
    let mut s: &str = &text;
    ui.add(
        egui::TextEdit::multiline(&mut s)
            .layouter(&mut layouter)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_rows(1)
            .desired_width(if wrap { ui.available_width() } else { f32::INFINITY }),
    )
}

/// A scrolling log whose text can be selected (operator, 2026-11-19: "I cant
/// select and scroll up"): a drag inside it selects - it never scrolls the
/// log, which took the gesture before - and while a selection is dragged past
/// the log's top or bottom edge the log scrolls that way, faster the further
/// out, as a text editor does. The wheel scrolls it as always. `area` is the
/// caller's ScrollArea (its id, height, stick-to-bottom).
pub fn log_scroll<R>(area: egui::ScrollArea, ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let out = area.scroll_source(egui::scroll_area::ScrollSource { scroll_bar: true, mouse_wheel: true, drag: egui::scroll_area::DragScroll::Never }).show(ui, body);
    follow_selection(ui, &out);
    out.inner
}

/// `ScrollArea::show_rows`, except that the row a text selection started on
/// stays drawn after it scrolls out of view, and so does every row between it
/// and the view. egui drops a selection the moment the row holding either end
/// of it is not drawn, so dragging past the edge scrolled on and the
/// selection vanished (operator, 2026-12-16: "when scrolling down in console
/// while selecting, the scroll continues but the select disappears").
/// `keep` remembers that row between frames: set by a press inside the area,
/// cleared by a press outside it or Esc. Past `KEEP_MAX` rows from the view,
/// the row is let go rather than drawing the whole page every frame. Rows
/// get the same auto ids as with show_rows only if each takes the same
/// number of them; callers give a row's widgets an id from its index.
pub fn rows_keeping_selection<R>(
    area: egui::ScrollArea,
    ui: &mut egui::Ui,
    row_h: f32,
    total: usize,
    keep: &mut Option<usize>,
    add: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    const KEEP_MAX: usize = 5_000;
    let step = row_h + ui.spacing().item_spacing.y;
    area.show_viewport(ui, |ui, viewport| {
        ui.set_height((step * total as f32 - ui.spacing().item_spacing.y).max(0.0));
        let top = ui.max_rect().top();
        // A press in the view (not on its scroll bar) marks the row it is on.
        let view = ui.clip_rect();
        let (pressed, from, esc, click) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.press_origin(), i.key_pressed(egui::Key::Escape), i.pointer.primary_clicked()));
        // A click selects nothing: nothing to keep.
        if esc || click {
            *keep = None;
        } else if pressed {
            *keep = from.filter(|p| view.contains(*p) && p.x < view.right() - 12.0).map(|p| (((p.y - top) / step).max(0.0) as usize).min(total.saturating_sub(1)));
        }
        let mut lo = (viewport.min.y / step).floor() as usize;
        let mut hi = (viewport.max.y / step).ceil() as usize + 1;
        if hi > total {
            let n = hi.saturating_sub(lo);
            hi = total;
            lo = total.saturating_sub(n);
        }
        (lo, hi, *keep) = kept_range(lo, hi, total, *keep, KEEP_MAX);
        let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), (top + lo as f32 * step)..=(top + hi as f32 * step));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.skip_ahead_auto_ids(lo);
            add(ui, lo..hi)
        })
        .inner
    })
}

/// The rows to draw: the view's `lo..hi`, stretched to take in the kept row
/// `keep`, which is let go when it is gone or more than `max` rows away.
pub(crate) fn kept_range(lo: usize, hi: usize, total: usize, keep: Option<usize>, max: usize) -> (usize, usize, Option<usize>) {
    match keep {
        Some(k) if k < total && k + max >= lo && k <= hi + max => (lo.min(k), hi.max(k + 1), keep),
        _ => (lo, hi, None),
    }
}

/// While a drag that began inside a scroll area (a text selection) is held
/// past its top or bottom edge, or in the 10 px just inside it, the area
/// scrolls that way, faster the further out, so the selection reaches what
/// was hidden. The log panes had it since 2026-11-19; every pane with text
/// does since 2026-12-07 (operator: "select text and then have it scroll up
/// with me across the app"). Call it with the area's output, after `show`.
/// A touch drag scrolls the area itself, and a drag carrying something (a
/// tab, a file) is left alone.
pub fn follow_selection<R>(ui: &egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<R>) {
    let r = out.inner_rect;
    let (down, at, from, touch) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos(), i.pointer.press_origin(), i.any_touches()));
    let (true, false, Some(at), Some(from)) = (down, touch, at, from) else { return };
    if !r.contains(from) || egui::DragAndDrop::has_any_payload(ui.ctx()) {
        return;
    }
    // The scroll bar's own drag is egui's.
    if from.x > r.right() - 12.0 {
        return;
    }
    let dy = edge_overrun(r.top(), r.bottom(), at.y);
    if dy == 0.0 {
        return;
    }
    let max = (out.content_size.y - r.height()).max(0.0);
    let mut st = out.state;
    let to = (st.offset.y + dy.clamp(-60.0, 60.0) * 0.5).clamp(0.0, max);
    if to != st.offset.y {
        st.offset.y = to;
        st.store(ui.ctx(), out.id);
    }
    ui.ctx().request_repaint();
}

/// How far `y` is past the band 10 px inside `top`..`bottom`: negative above,
/// positive below, 0 inside.
fn edge_overrun(top: f32, bottom: f32, y: f32) -> f32 {
    const BAND: f32 = 10.0;
    if bottom - top < 4.0 * BAND {
        return if y < top { y - top } else if y > bottom { y - bottom } else { 0.0 };
    }
    if y < top + BAND {
        y - (top + BAND)
    } else if y > bottom - BAND {
        y - (bottom - BAND)
    } else {
        0.0
    }
}

/// `lines` in one ink, as `selectable_job`.
pub fn selectable_lines(ui: &mut egui::Ui, lines: &[String], font: egui::FontId, color: Color32, wrap: bool) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(&lines.join("\n"), 0.0, egui::TextFormat { font_id: font, color, ..Default::default() });
    selectable_job(ui, job, wrap)
}

pub fn menu_sep(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
}

/// A filled call-to-action in the brand signal, like .btn-primary.
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).color(bg()).font(display(13.0))).fill(primary()).stroke(Stroke::NONE).corner_radius(RADIUS).min_size(egui::vec2(0.0, 24.0))
}

/// A view with nothing in it yet: what is missing, then what to do about it,
/// in the middle of the room and in ink that reads.
pub fn empty(ui: &mut egui::Ui, title: &str, how: &str) {
    ui.add_space((ui.available_height() * 0.22).clamp(16.0, 160.0));
    ui.vertical_centered(|ui| {
        ui.set_max_width((ui.available_width() - 32.0).clamp(120.0, 440.0));
        ui.label(egui::RichText::new(title).font(display(15.0)).color(text_strong()));
        ui.add_space(2.0);
        ui.add(egui::Label::new(egui::RichText::new(how).size(13.0).color(text())).wrap());
    });
}

/// A dialog over everything: one frame for all of them - the windows' fill,
/// edge and corners, and the same room inside. egui's own is a menu's, with a
/// menu's 6 px at the sides, which every dialog that did not say otherwise had.
pub fn dialog(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::new(id))
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(dialog_margin(ctx))))
        .backdrop_color(Color32::from_black_alpha(if is_light() { 70 } else { 140 }))
}

/// The room inside a dialog's edge.
pub fn dialog_margin(ctx: &egui::Context) -> i8 {
    if ctx.content_rect().width() < 600.0 { 14 } else { 22 }
}

/// A dialog's content width: what it wants, or what the window has once the
/// margins and 8 points either side are taken.
pub fn dialog_width(ctx: &egui::Context, want: f32) -> f32 {
    want.min(ctx.content_rect().width() - 2.0 * f32::from(dialog_margin(ctx)) - 16.0).max(200.0)
}

/// A dialog's title, the same size in each.
pub fn dialog_title(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(display(18.0)).color(text_strong())).wrap());
}

/// One of a few views or settings side by side, of which one is in use: bold,
/// on a tint, with the bar under it. Every such row draws this (2026-12-23:
/// there were four - a tint, a grey patch, a white box and a bare label).
pub fn segment(ui: &mut egui::Ui, name: &str, on: bool, enabled: bool, size: f32) -> Response {
    let ink = if on { text_strong() } else if enabled { muted() } else { hush() };
    let t = egui::RichText::new(name).font(if on { display(size) } else { FontId::proportional(size) }).color(ink);
    // The bold label is wider: every one keeps the bold's width, so choosing
    // one does not shift the rest.
    let w = ui.painter().layout_no_wrap(name.to_owned(), display(size), ink).size().x + ui.spacing().button_padding.x * 2.0;
    let r = ui.add_enabled(enabled, egui::Button::selectable(on, t).min_size(egui::vec2(w.ceil(), 0.0)));
    if on {
        selected_bar(ui.painter(), r.rect);
    }
    r
}

/// A pane: one bordered box filling the space it is given - and never more.
/// It draws in a child bounded by that space and claims exactly it from the
/// parent: the panes sit in resizable panels, which grow to whatever their
/// content asks for, so a pane asking a few pixels too many grew the Console
/// a little on every repaint while output streamed (2026-10-13).
pub fn pane<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let inner = egui::Frame::new()
        .fill(bg().gamma_multiply(win_alpha()))
        .stroke(Stroke::new(1.0, pane_brd()))
        .corner_radius(CornerRadius::same(WIN_RADIUS))
        .show(&mut child, |ui| {
            ui.set_min_size(ui.available_size());
            ui.set_clip_rect(ui.max_rect().intersect(rect));
            add(ui)
        })
        .inner;
    ui.allocate_rect(rect, Sense::hover());
    inner
}

/// A full-width row of height `h` on `fill`, ruled underneath, laid out left
/// to right: a pane's tab strip (`TAB_H`, `pane_hdr()`) or toolbar (`TOOL_H`, `bg()`).
pub fn strip<R>(ui: &mut egui::Ui, h: f32, fill: Color32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    strip_wrapping(ui, h, fill, 560.0, add)
}

/// `strip` for a row that needs `needs` points: narrower, it wraps.
pub fn strip_wrapping<R>(ui: &mut egui::Ui, h: f32, fill: Color32, needs: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // A toolbar on a phone wraps onto more lines (operator, 2026-10-24:
    // "could be smoother management on mobile", IMG_8268: Builds' views ran
    // to "Que" at the edge and the hidden sideways scroll gave no sign there
    // was more). Every choice is on screen and a tap away. Tab strips keep
    // one row: their tabs are the panes'.
    let w = ui.available_width();
    // A headset's ray or a finger needs a taller row (operator, 2026-12-20:
    // "on metaquest it should be easier to push buttons"); every strip
    // grows by the same amount, so panes stay level with each other.
    let is_tab = h == TAB_H;
    let h = if crate::ui::kit::device::coarse() { h + 12.0 } else { h };
    if w < needs && !is_tab {
        let top = ui.cursor().min;
        let bg = ui.painter().add(egui::Shape::Noop);
        // One row's height: further rows wrap below it, and a widget sized to
        // available_height gets the row, not infinity - an unbounded child sent
        // the row, and everything after the strip, off the page (2026-10-24,
        // Builds and Go drew nothing below their first wrapped strip).
        let mut child = ui.new_child(UiBuilder::new().max_rect(egui::Rect::from_min_size(top, egui::vec2(w, h - 1.0))).layout(Layout::left_to_right(Align::Center).with_main_wrap(true)));
        child.spacing_mut().item_spacing = egui::vec2(2.0, 4.0);
        child.set_min_height(h - 1.0);
        let out = add(&mut child);
        let bottom = child.min_rect().bottom();
        let bottom = if bottom.is_finite() { bottom.min(top.y + 8.0 * h) } else { top.y + h - 1.0 };
        let used = egui::Rect::from_min_max(top, egui::pos2(top.x + w, bottom.max(top.y + h - 1.0) + 1.0));
        ui.painter().set(bg, egui::epaint::RectShape::filled(used, 0, fill));
        ui.painter().hline(used.x_range(), used.bottom() - 0.5, Stroke::new(1.0, pane_brd()));
        ui.allocate_rect(used, Sense::hover());
        return out;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
    // A tab strip is a window's top row: rounded with it, and as see-through.
    let top = if is_tab { WIN_RADIUS } else { 0 };
    ui.painter().rect_filled(rect, CornerRadius { nw: top, ne: top, sw: 0, se: 0 }, fill);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, pane_brd()));
    let inner = rect.with_max_y(rect.bottom() - 1.0);
    // A child the parent does not grow with, clipped to the strip: a row of
    // buttons wider than a phone used to widen egui's layout for everything
    // under it, so a chart's right end (now) and the composer's Send sat off
    // the screen with no way to reach them (operator, 2026-10-18: "the right
    // side of the screen keeps having things that go off of that"). A narrow
    // tab strip scrolls sideways instead.
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.x = 2.0;
    if inner.width() < 560.0 {
        egui::ScrollArea::horizontal()
            .id_salt(("strip", inner.min.x as i32, inner.min.y as i32))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height(inner.height())
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.set_min_height(inner.height());
                ui.horizontal_centered(|ui| add(ui)).inner
            })
            .inner
    } else {
        add(&mut child)
    }
}

/// The mark of what is selected - a tab, a segment, a view: a thick bar in
/// the strongest text colour along `rect`'s foot. A shape and a lightness,
/// so it reads whatever colours a person can tell apart (2026-11-29).
pub fn selected_bar(p: &egui::Painter, rect: Rect) {
    let r = Rect::from_min_max(egui::pos2(rect.left() + 5.0, rect.bottom() - 2.5), egui::pos2(rect.right() - 5.0, rect.bottom()));
    p.rect_filled(r, 1.25, text_strong());
}

/// One tab in a strip, RStudio's way: the active tab takes the pane's colour,
/// a bold label and a bar along its foot (selected_bar). `dot` paints a status
/// light before the label; `closable` adds an × that reports through the
/// second value.
pub fn tab(ui: &mut egui::Ui, label: &str, active: bool, dot: Option<Color32>, closable: bool) -> (Response, bool) {
    let color = if active { text_strong() } else { muted() };
    let font = if active { display(12.0) } else { FontId::proportional(12.0) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let lead = if dot.is_some() { 14.0 } else { 0.0 };
    let tail = if closable { 16.0 } else { 0.0 };
    let size = egui::vec2(galley.size().x + 16.0 + lead + tail, ui.available_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    if active {
        p.rect_filled(rect, 0.0, bg());
        selected_bar(p, rect);
    } else if resp.hovered() {
        p.rect_filled(rect, 0.0, surface_hi());
    }
    p.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, pane_brd()));
    let x = rect.left() + 8.0;
    if let Some(c) = dot {
        p.circle_filled(egui::pos2(x + 4.0, rect.center().y), 3.5, c);
    }
    p.galley(egui::pos2(x + lead, rect.center().y - galley.size().y / 2.0), galley, color);
    let mut closed = false;
    if closable {
        let r = Rect::from_center_size(egui::pos2(rect.right() - 13.0, rect.center().y), egui::vec2(14.0, 14.0));
        let x = ui.interact(r, resp.id.with("close"), Sense::click());
        let c = if x.hovered() { text_strong() } else { hush() };
        if x.hovered() {
            ui.painter().rect_filled(r, 0.0, surface_hi());
        }
        let d = 3.5;
        ui.painter().line_segment([r.center() + egui::vec2(-d, -d), r.center() + egui::vec2(d, d)], Stroke::new(1.2, c));
        ui.painter().line_segment([r.center() + egui::vec2(-d, d), r.center() + egui::vec2(d, -d)], Stroke::new(1.2, c));
        closed = x.on_hover_text("close").clicked();
    }
    (resp, closed)
}

/// The drawn glyph for a symbol a toolbar was given as text: fonts draw ⟳ ◀
/// ▶ at odd sizes and weights, and not at all in some builds (the glyph
/// test). One table, so every bar that says "⟳" gets the same reload.
/// A toolbar label that has a glyph: the glyph, and the word it stands for
/// ("" when the symbol is all there is to say). Every pane's bar draws these
/// as icons named in their tips (operator, 2026-12-04: "wrap run source etc
/// those should be icons and if you hover over they give you info, this
/// should be the same everywhere").
fn tool_glyph(text: &str) -> Option<(crate::ui::kit::icons::Glyph, &'static str)> {
    use crate::ui::kit::icons::Glyph;
    Some(match text {
        "⟳" | "↻" => (Glyph::Refresh, ""),
        "◀" | "‹" => (Glyph::Back, ""),
        "▶" | "›" => (Glyph::Forward, ""),
        "✕" | "×" => (Glyph::Close, ""),
        "↗" => (Glyph::Open, ""),
        "+" => (Glyph::Plus, ""),
        "−" => (Glyph::Minus, ""),
        "■" => (Glyph::Halt, ""),
        "⤓" => (Glyph::Download, ""),
        "■ Stop" | "■ stop" => (Glyph::Halt, "Stop"),
        "Save" => (Glyph::Save, "Save"),
        "Find" => (Glyph::Search, "Find"),
        "in files" => (Glyph::FindFiles, "Find in files"),
        "Render" => (Glyph::Render, "Render"),
        "▶ Run" => (Glyph::Play, "Run"),
        "Source" => (Glyph::Source, "Source"),
        "Run Chunk" => (Glyph::Chunk, "Run chunk"),
        "Run Cell" => (Glyph::Chunk, "Run cell"),
        "Run All" => (Glyph::RunAll, "Run all"),
        "Debug" => (Glyph::Bug, "Debug"),
        "Outline" => (Glyph::Outline, "Outline"),
        "Copy" | "copy" => (Glyph::Copy, "Copy"),
        "Copy JSON" => (Glyph::Copy, "Copy JSON"),
        "Clear" => (Glyph::Clear, "Clear"),
        "Terminal" => (Glyph::Terminal, "Terminal"),
        "Format" => (Glyph::Format, "Format"),
        "Check" => (Glyph::Lint, "Check"),
        _ => return None,
    })
}

/// A toolbar button: a registered glyph (bar.rs) when `text` is one of the
/// labels above, named in its tip, else the word, both as the bar draws them.
pub fn tool(ui: &mut egui::Ui, text: &str, tip: &str) -> Response {
    tool_if(ui, true, text, tip)
}

/// The ↗ that opens something in a new tab: the registered Open glyph, on a
/// target sized for a finger or a headset's ray (operator, 2026-11-24: "it
/// also needs to be easier to push").
pub fn out_button(ui: &mut egui::Ui, on: bool, tip: &str) -> Response {
    crate::ui::kit::bar::glyph(ui, crate::ui::kit::icons::Glyph::Open, tip, on)
}

/// Same, greyed out unless `on`.
pub fn tool_if(ui: &mut egui::Ui, on: bool, text: &str, tip: &str) -> Response {
    if let Some((g, word)) = tool_glyph(text) {
        return crate::ui::kit::bar::glyph_named(ui, g, word, tip, on);
    }
    crate::ui::kit::bar::word(ui, text, tip, on)
}

/// A thin upright rule between groups of toolbar buttons.
pub fn tool_sep(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(9.0, 16.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, pane_brd()));
}

/// The maximize / restore control at a pane's top right: one window when it
/// would zoom, two when it would restore. The bar's own size, like the
/// open-in-a-page button beside it (they differed; operator, 2026-12-20).
pub fn zoom_button(ui: &mut egui::Ui, zoomed: bool) -> bool {
    use crate::ui::kit::icons::Glyph;
    let (g, tip) = if zoomed { (Glyph::Unzoom, "restore all panes (Ctrl+Shift+0)") } else { (Glyph::Zoom, "zoom this pane") };
    crate::ui::kit::bar::glyph(ui, g, tip, true).clicked()
}

#[cfg(test)]
mod tests {
    use super::PALETTES;

    /// WCAG 2 contrast: text 4.5:1 on every ground it sits on, accents 3:1.
    #[test]
    fn text_contrast() {
        fn lum(h: u32) -> f64 {
            let c = |s: u32| {
                let x = ((h >> s) & 255) as f64 / 255.0;
                if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
        }
        let ratio = |a: u32, b: u32| {
            let (a, b) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for p in PALETTES {
            for ground in [p.bg, p.surface, p.surface_hi, p.ground] {
                for (name, fg, floor) in [("text", p.text, 4.5), ("muted", p.muted, 4.5), ("hush", p.hush, 4.5), ("comment", p.comment, 4.5), ("primary", p.primary, 3.0), ("amber", p.amber, 3.0), ("alt", p.alt, 3.0), ("ok", p.ok, 3.0)] {
                    let r = ratio(fg, ground);
                    assert!(r >= floor, "{}: {name} {fg:06x} on {ground:06x} is {r:.2}:1, under {floor}:1", p.name);
                }
            }
        }
    }

    /// Every symbol a string in the UI uses can be drawn by the fonts we
    /// ship - else it is an empty box on screen (operator screenshot,
    /// 2026-10-18: "we're missing icons": ＋ and ◐ were boxes).
    /// One spinner, one dialog frame: egui's own redraw the window without
    /// pause and open with a menu's margins. (The session-ended card is its
    /// own: a photograph runs to its edges; New from a framework sizes its own.)
    #[test]
    fn dialogs_and_spinners_come_from_the_kit() {
        fn walk(d: &std::path::Path, bad: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, bad);
                } else if !p.ends_with("kit/theme.rs") && !p.ends_with("kit/spinner.rs") {
                    let t = std::fs::read_to_string(&p).unwrap_or_default();
                    for (n, l) in t.lines().enumerate() {
                        let own = l.contains("\"session-ended\"") || l.contains("egui::Modal::new(id).area(area)");
                        if l.contains("ui.spinner()") || l.contains("egui::Spinner") || (l.contains("Modal::new(") && !own) {
                            bad.push(format!("{}:{}: {}", p.display(), n + 1, l.trim()));
                        }
                    }
                }
            }
        }
        let mut bad = Vec::new();
        walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui")), &mut bad);
        assert!(bad.is_empty(), "use theme::dialog and kit::spinner::Spinner:\n{}", bad.join("\n"));
    }

    /// Bold text takes the pressed widget's ink (egui strong_text_color): it
    /// must read on a pane, so it is the strongest one.
    #[test]
    fn bold_text_takes_the_strongest_ink() {
        let ctx = eframe::egui::Context::default();
        super::set_palette(&ctx, super::current());
        assert_eq!(ctx.global_style().visuals.strong_text_color(), super::text_strong());
    }

    #[test]
    fn every_symbol_in_the_ui_has_a_glyph() {
        use eframe::egui::{epaint::text::{Fonts, TextOptions}, FontFamily, FontId};
        let mut fonts = Fonts::new(TextOptions::default(), super::fonts());
        // Every .rs under src/, at any depth: the code lives in directories by
        // system (ARCHITECTURE.md), and a list of folders here went stale.
        let mut files = vec![];
        let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        assert!(files.len() > 80, "found only {} source files", files.len());
        let mut missing = std::collections::BTreeMap::<char, String>::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                // Only inside string literals: comments may say what they like.
                for (k, part) in line.split('"').enumerate() {
                    if k % 2 == 0 {
                        continue;
                    }
                    // The face the line sets it in: mono where it says so.
                    let fam = if line.contains("monospace()") || line.contains("FontId::monospace") { FontFamily::Monospace } else { FontFamily::Proportional };
                    for c in part.chars().filter(|c| !c.is_ascii() && !c.is_alphabetic()) {
                        if !fonts.has_glyph(&FontId::new(12.0, fam.clone()), c) {
                            missing.entry(c).or_insert_with(|| format!("{} ({fam:?})", f.file_name().unwrap().to_string_lossy()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "no glyph for: {missing:?}");
    }

    fn lum(h: u32) -> f64 {
        let f = |c: u32| {
            let x = c as f64 / 255.0;
            if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f((h >> 16) & 255) + 0.7152 * f((h >> 8) & 255) + 0.0722 * f(h & 255)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Code and body text read at 4.5:1 (WCAG AA) in every look; dim text and
    /// the accent at 3:1. A palette edit that breaks this fails here, not on
    /// someone's screen (operator, 2026-10-16: "hard to read code in light mode").
    #[test]
    fn every_palette_is_readable() {
        for p in PALETTES {
            for (what, c) in [("keyword", p.keyword), ("operator", p.operator), ("number", p.number), ("function", p.function), ("string", p.string), ("comment", p.comment), ("text", p.text)] {
                let r = contrast(c, p.code);
                assert!(r >= 4.5, "{}: {what} {c:06x} on {:06x} is {r:.2}:1", p.name, p.code);
            }
            assert!(contrast(p.muted, p.bg) >= 4.5, "{}: muted", p.name);
            for (what, c) in [("hush", p.hush), ("primary", p.primary), ("alt", p.alt)] {
                assert!(contrast(c, p.bg) >= 3.0, "{}: {what}", p.name);
            }
        }
    }
}

#[cfg(test)]
mod follow_tests {
    #[test]
    fn a_drag_past_an_edge_scrolls_that_way_faster_further_out() {
        let e = super::edge_overrun;
        assert_eq!(e(100.0, 500.0, 300.0), 0.0);
        assert!(e(100.0, 500.0, 105.0) < 0.0, "inside the top band: up");
        assert!(e(100.0, 500.0, 40.0) < e(100.0, 500.0, 90.0), "further out, faster");
        assert!(e(100.0, 500.0, 520.0) > 0.0, "below: down");
        assert_eq!(e(100.0, 120.0, 105.0), 0.0, "a short area has no band");
    }
}

#[cfg(test)]
mod kept_range_tests {
    use super::kept_range;

    #[test]
    fn the_row_a_selection_started_on_stays_drawn_with_all_between() {
        // Started on row 3, scrolled down to rows 40..60.
        assert_eq!(kept_range(40, 60, 100, Some(3), 5_000), (3, 60, Some(3)));
        // Started below, scrolled up.
        assert_eq!(kept_range(0, 20, 100, Some(90), 5_000), (0, 91, Some(90)));
        // Nothing kept: the view alone.
        assert_eq!(kept_range(40, 60, 100, None, 5_000), (40, 60, None));
        // Too far away, or the row is gone: let go.
        assert_eq!(kept_range(9_000, 9_040, 10_000, Some(3), 5_000), (9_000, 9_040, None));
        assert_eq!(kept_range(0, 20, 10, Some(50), 5_000), (0, 20, None));
    }
}

/// The page behind the canvas takes the palette's ground (browser only).
/// The canvas stops at the screen's safe area (web/index.html), and the strip
/// left below it on a phone is this colour, the bottom bar's fill, so the bar
/// runs on to the window's edge in every palette, light ones too
/// (operator, 2026-12-16, IMG_9398).
pub fn sync_page_ground() {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        thread_local! {
            static SET: std::cell::Cell<Option<Color32>> = const { std::cell::Cell::new(None) };
        }
        let c = ground();
        if SET.with(|s| s.get()) == Some(c) {
            return;
        }
        let css = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
        for e in [doc.document_element(), doc.body().map(Into::into)].into_iter().flatten() {
            let _ = e.unchecked_ref::<web_sys::HtmlElement>().style().set_property("background", &css);
        }
        if let Some(m) = doc.query_selector("meta[name=theme-color]").ok().flatten() {
            let _ = m.set_attribute("content", &css);
        }
        SET.with(|s| s.set(Some(c)));
    }
}
