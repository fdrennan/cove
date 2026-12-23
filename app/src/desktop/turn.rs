//! The desktop window's event loop, turning GTK's beside its own.
//!
//! A page in App or the Viewer is WebKitGTK's, which paints and takes input
//! only while GTK's loop turns, on this thread. Until 2026-12-23 each frame of
//! Cove turned it and asked for the next frame 16 ms later, so a page on
//! screen meant drawing the whole of Cove up to 60 times a second for nothing.
//! Where the stack's Mesa has no driver for the GPU (gl.rs) the processor does
//! that drawing, and every wait of the main thread was for it: the window
//! answered in 65 ms in place of 7 on 24 cores, and on the operator's laptop
//! GNOME said "Cove is not responding".
//!
//! Here GTK is turned when it is due and Cove draws when Cove has changed.

use std::time::{Duration, Instant};

use eframe::{EframeWinitApplication, UserEvent};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

struct Turning<'a> {
    cove: EframeWinitApplication<'a>,
    ctx: std::rc::Rc<std::cell::OnceCell<eframe::egui::Context>>,
    due: Option<Instant>,
}

/// The sooner of what the window waits for and GTK's next turn.
fn sooner(flow: ControlFlow, due: Option<Instant>) -> ControlFlow {
    match (flow, due) {
        (ControlFlow::Wait, Some(t)) => ControlFlow::WaitUntil(t),
        (ControlFlow::WaitUntil(a), Some(b)) => ControlFlow::WaitUntil(a.min(b)),
        (f, _) => f,
    }
}

impl ApplicationHandler<UserEvent> for Turning<'_> {
    fn about_to_wait(&mut self, l: &ActiveEventLoop) {
        self.cove.about_to_wait(l);
        let now = Instant::now();
        if self.due.is_none_or(|t| now >= t) {
            // Timed from after the turn, so a busy page leaves the window its share.
            self.due = super::webview::turn().map(|d| Instant::now() + d);
            if super::webview::f11_waiting() {
                if let Some(c) = self.ctx.get() {
                    c.request_repaint();
                }
            }
        }
        l.set_control_flow(sooner(l.control_flow(), self.due));
    }
    fn resumed(&mut self, l: &ActiveEventLoop) {
        self.cove.resumed(l);
    }
    fn window_event(&mut self, l: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        self.cove.window_event(l, id, e);
    }
    fn new_events(&mut self, l: &ActiveEventLoop, cause: StartCause) {
        self.cove.new_events(l, cause);
    }
    fn user_event(&mut self, l: &ActiveEventLoop, e: UserEvent) {
        self.cove.user_event(l, e);
    }
    fn device_event(&mut self, l: &ActiveEventLoop, id: DeviceId, e: DeviceEvent) {
        self.cove.device_event(l, id, e);
    }
    fn suspended(&mut self, l: &ActiveEventLoop) {
        self.cove.suspended(l);
    }
    fn exiting(&mut self, l: &ActiveEventLoop) {
        self.cove.exiting(l);
    }
    fn memory_warning(&mut self, l: &ActiveEventLoop) {
        self.cove.memory_warning(l);
    }
}

/// `eframe::run_native`, on this loop.
pub(crate) fn run<'a>(name: &str, options: eframe::NativeOptions, make: eframe::AppCreator<'a>) -> eframe::Result<()> {
    let events = EventLoop::<UserEvent>::with_user_event().build()?;
    let ctx = std::rc::Rc::new(std::cell::OnceCell::new());
    let seen = ctx.clone();
    let make: eframe::AppCreator<'a> = Box::new(move |cc| {
        let _ = seen.set(cc.egui_ctx.clone());
        make(cc)
    });
    let cove = eframe::create_native(name, options, make, &events);
    events.run_app(&mut Turning { cove, ctx: ctx.clone(), due: Some(Instant::now() + Duration::from_millis(16)) })?;
    // eframe keeps why a window could not be made to itself on this path.
    if ctx.get().is_none() {
        return Err(eframe::Error::AppCreation("Cove could not open its window: no working OpenGL here. COVE_DESK=0 starts it without the App panel's page.".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_wakes_for_whichever_is_sooner() {
        let t = Instant::now();
        let later = t + Duration::from_secs(1);
        assert_eq!(sooner(ControlFlow::Wait, None), ControlFlow::Wait);
        assert_eq!(sooner(ControlFlow::Wait, Some(t)), ControlFlow::WaitUntil(t));
        assert_eq!(sooner(ControlFlow::WaitUntil(later), Some(t)), ControlFlow::WaitUntil(t));
        assert_eq!(sooner(ControlFlow::WaitUntil(t), Some(later)), ControlFlow::WaitUntil(t));
        assert_eq!(sooner(ControlFlow::Poll, Some(t)), ControlFlow::Poll);
    }
}
