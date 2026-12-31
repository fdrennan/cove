//! The agents running, behind the words that count them: "3 running" in the
//! pane's bar opens a list, one row per run, with what it was asked and what
//! it is doing. A click on a row goes to it in the thread; its square stops it
//! (operator, 2026-12-31: "should be able to easily see active agents running
//! by clicking on the agents running text").

use std::collections::HashMap;

use crate::api::{AgentEvent, AgentTurn};
use crate::ui::kit::{bar, device, icons, theme};
use eframe::egui::{self, RichText};

/// One run going.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    /// What it was asked, on one line.
    pub asked: String,
    pub doing: String,
    /// When it was sent, Unix seconds; 0 unknown.
    pub at: i64,
    /// Who sent it, when not the person looking.
    pub by: String,
    pub agent: String,
}

/// What was asked of the list.
pub enum Act {
    Go(String),
    Stop(String),
}

/// What a run is doing, from its last step: "editing r/home.r",
/// "working · Bash", "thinking…".
pub fn doing(events: &[AgentEvent]) -> String {
    events.iter().rev().find(|e| e.kind == "tool").map_or("thinking…".to_owned(), |e| match super::edit_target(&e.text) {
        Some(f) => format!("editing {}", f.rsplitn(3, '/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")),
        None => format!("working · {}", e.text.split(" · ").next().unwrap_or("")),
    })
}

/// The runs going in a thread, in its order.
pub fn rows(turns: &[AgentTurn], live: &HashMap<String, u64>) -> Vec<Row> {
    turns
        .iter()
        .filter(|t| !t.done && (t.id.starts_with('+') || live.contains_key(&t.id)))
        .map(|t| {
            let asked = super::spoken::plain(super::shown_prompt(&t.prompt));
            let asked: String = asked.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(160).collect();
            Row {
                id: t.id.clone(),
                asked: if asked.is_empty() { "(no message)".to_owned() } else { asked },
                doing: if t.id.starts_with('+') { "starting…".to_owned() } else { doing(&t.events) },
                at: t.at,
                by: t.by.clone(),
                agent: t.agent.clone(),
            }
        })
        .collect()
}

/// "for 4 min": how long a run has been going.
fn long(at: i64, now: i64) -> String {
    match (now - at).max(0) {
        _ if at <= 0 => String::new(),
        s if s < 60 => "under a minute".to_owned(),
        s if s < 3600 => format!("{} min", s / 60),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

/// `word` ("3 running") as a control that opens the list under it.
pub fn menu(ui: &mut egui::Ui, word: &str, rows: &[Row]) -> Option<Act> {
    let id = ui.id().with("agents-running");
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let g = if open { icons::Glyph::ChevronUp } else { icons::Glyph::ChevronDown };
    let r = bar::live(ui, g, word, "see each agent running, go to it or stop it", bar::Weight::Primary);
    let mut act = None;
    egui::Popup::menu(&r).id(id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let w = 360f32.min(ui.ctx().content_rect().width() - 32.0);
        theme::chrome_menu(ui, w);
        ui.set_width(w);
        if rows.is_empty() {
            ui.label(RichText::new("Nothing is running now").size(13.0).color(theme::text()));
        }
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for row in rows {
                if let Some(a) = one(ui, w, row) {
                    if matches!(a, Act::Go(_)) {
                        ui.close();
                    }
                    act = Some(a);
                }
            }
        });
        // The steps move on while the list is open.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(700));
    });
    act
}

fn one(ui: &mut egui::Ui, w: f32, row: &Row) -> Option<Act> {
    let coarse = device::coarse();
    let (tall, side) = if coarse { (56.0, 40.0) } else { (46.0, 26.0) };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, tall), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::surface_hi());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // A turn still starting has no run to stop yet.
    let stoppable = !row.id.starts_with('+');
    let text_w = w - 16.0 - if stoppable { side + 6.0 } else { 0.0 };
    let line = |t: String, size: f32, c: egui::Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        ui.painter().layout_job(job)
    };
    let mut facts = vec![row.doing.clone()];
    let since = long(row.at, crate::ui::software::now_secs());
    facts.extend([since, row.agent.clone(), if row.by.is_empty() { String::new() } else { format!("{}'s Exec", row.by) }].into_iter().filter(|s| !s.is_empty()));
    let top = line(row.asked.clone(), 13.5, theme::text_strong());
    let under = line(facts.join(" · "), 12.5, theme::text());
    let y = rect.center().y;
    ui.painter().galley(egui::pos2(rect.left() + 8.0, y - top.size().y - 1.0), top, theme::text_strong());
    ui.painter().galley(egui::pos2(rect.left() + 8.0, y + 2.0), under, theme::text());
    let name = format!("{}, {}", row.asked, row.doing);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let mut act = resp.clicked().then(|| Act::Go(row.id.clone()));
    if stoppable {
        let r = egui::Rect::from_center_size(egui::pos2(rect.right() - 4.0 - side / 2.0, y), egui::vec2(side, side));
        if bar::glyph_at(ui, r, ui.id().with(("stop-run", &row.id)), icons::Glyph::Halt, "stop this run").clicked() {
            act = Some(Act::Stop(row.id.clone()));
        }
    }
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, prompt: &str, done: bool, steps: &[&str]) -> AgentTurn {
        AgentTurn { id: id.into(), prompt: prompt.into(), done, events: steps.iter().map(|s| AgentEvent { kind: "tool".into(), text: (*s).into() }).collect(), ..Default::default() }
    }

    #[test]
    fn the_list_holds_what_is_running_and_says_what_each_does() {
        let live = HashMap::from([("a".to_owned(), 0), ("c".to_owned(), 0)]);
        let turns = [turn("z", "old", true, &[]), turn("a", "fix\nthe  chart", false, &["Read · x", "Bash · ls"]), turn("c", "", false, &[]), turn("gone", "lost", false, &[]), turn("+1", "new", false, &[])];
        let r = rows(&turns, &live);
        assert_eq!(r.iter().map(|r| (r.id.as_str(), r.asked.as_str(), r.doing.as_str())).collect::<Vec<_>>(), [("a", "fix the chart", "working · Bash"), ("c", "(no message)", "thinking…"), ("+1", "new", "starting…")]);
    }

    #[test]
    fn how_long_it_has_run() {
        assert_eq!((long(0, 99), long(100, 130), long(100, 400), long(0 + 1, 7_321)), (String::new(), "under a minute".into(), "5 min".into(), "2 h 2 min".into()));
    }

    /// Drawn and clicked as a person does: the count opens the list, a row
    /// goes to its run, the square at its end stops it.
    #[test]
    fn a_click_on_the_count_opens_the_list_and_a_row_goes_to_its_run() {
        let ctx = egui::Context::default();
        let rows = rows(&[turn("a", "first", false, &[]), turn("b", "second", false, &[])], &HashMap::from([("a".to_owned(), 0), ("b".to_owned(), 0)]));
        let mut t = 0.0;
        // One frame; `at` clicked in it. Gives back the act and the rects of the drawn text.
        let mut frame = |at: Option<egui::Pos2>| {
            let mut act = None;
            for down in [None, Some(true), Some(false), None] {
                t += 0.05;
                let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))), time: Some(t), ..Default::default() };
                if let Some(p) = at {
                    input.events.push(egui::Event::PointerMoved(p));
                    if let Some(pressed) = down {
                        input.events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
                    }
                }
                let mut out = ctx.run_ui(input, |ui| {
                    if let Some(a) = menu(ui, "2 running", &rows) {
                        act = Some(a);
                    }
                });
                out.textures_delta.clear();
            }
            act
        };
        assert!(frame(None).is_none());
        assert!(frame(Some(egui::pos2(30.0, 14.0))).is_none());
        // The list hangs under the count: the second row is its lower half.
        let list = ctx.memory(|m| m.areas().visible_layer_ids()).into_iter().filter(|l| l.order == egui::Order::Foreground).find_map(|l| ctx.memory(|m| m.area_rect(l.id))).expect("the list is open");
        let second = egui::pos2(list.center().x, list.center().y + 24.0);
        let stop = frame(Some(egui::pos2(list.right() - 24.0, second.y)));
        assert!(matches!(&stop, Some(Act::Stop(i)) if i == "b"), "the square stops the second run");
        let go = frame(Some(second));
        assert!(matches!(&go, Some(Act::Go(i)) if i == "b"), "the row goes to the second run");
        frame(None);
        assert!(!ctx.memory(|m| m.areas().visible_layer_ids()).into_iter().any(|l| l.order == egui::Order::Foreground), "going to a run closes the list");
    }
}
