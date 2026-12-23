//! The sign that something is on its way: dots in a ring, the lit one going
//! round. It steps ten times a second. egui's own asks for a new frame of the
//! whole window as fast as the screen refreshes, so one spinner anywhere kept
//! Cove drawing 60 frames a second for as long as a page took to answer.

use eframe::egui::{self, Color32, Response, Sense, Vec2};

use super::theme;

const DOTS: usize = 8;
const STEP: f64 = 0.1;

#[derive(Default)]
#[must_use = "add it with ui.add"]
pub struct Spinner {
    size: Option<f32>,
    color: Option<Color32>,
}

impl Spinner {
    pub fn new() -> Self {
        Spinner::default()
    }
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
}

impl egui::Widget for Spinner {
    fn ui(self, ui: &mut egui::Ui) -> Response {
        let side = self.size.unwrap_or(16.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::ProgressIndicator));
        if ui.is_rect_visible(rect) {
            let now = ui.input(|i| i.time);
            let lit = (now / STEP) as usize % DOTS;
            let ink = self.color.unwrap_or_else(theme::text_strong);
            let dot = (side * 0.09).max(1.0);
            let ring = side / 2.0 - dot - 0.5;
            for k in 0..DOTS {
                // How far behind the lit one: a tail fading over the ring.
                let behind = (lit + DOTS - k) % DOTS;
                let a = 1.0 - behind as f32 / DOTS as f32 * 0.85;
                let at = rect.center() + ring * Vec2::angled(k as f32 / DOTS as f32 * std::f32::consts::TAU);
                ui.painter().circle_filled(at, dot, ink.gamma_multiply(a));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(STEP - now % STEP));
        }
        resp
    }
}
