//! Publish to Posit Connect Cloud: the App pane's Publish, like RStudio's
//! and Workbench's blue Publish button (operator, 2026-12-04: "push button
//! deployment to posit cloud for all posit supported frameworks, should be
//! easy like in rstudio with push button publish though let user know its
//! external"). One window: what goes where (outside ndexr, said first), the
//! account, a title, the files ticked, Publish, the log as it goes, and the
//! address when it lands. A second Publish goes to the same content. The
//! machine side is host/posit.rs.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{JobView, PositView, Query};
use crate::backend::Backend;
use crate::ui::kit::theme;

type Slot<T> = Arc<Mutex<Option<T>>>;

/// Where people make the client ID and secret, and see their account's name
/// (Posit's docs, docs.posit.co/connect-cloud/user/publish/console-or-terminal.html).
const CREDENTIALS_AT: &str = "https://login.posit.cloud/identity/credentials";
const WHOAMI_AT: &str = "https://connect.posit.cloud/whoami";

#[derive(Default)]
pub struct PublishPosit {
    pub open: bool,
    host: String,
    view: Slot<Result<PositView, String>>,
    asked: bool,
    /// The files as ticked here, once the view is in.
    picks: Vec<(String, bool)>,
    title: String,
    /// The account form: shown when none is kept, or on Change.
    form: bool,
    account: String,
    id: String,
    secret: String,
    said: Slot<Result<String, String>>,
    job: Slot<Result<JobView, String>>,
    job_at: f64,
    /// The publish this window started ended, and the view was asked again.
    settled: bool,
    /// Closed on Publish, the job followed in Background jobs: opened again
    /// only if Posit's tool could not even start.
    handed_off: bool,
}

impl PublishPosit {
    /// Open it for `host` (the App pane's Publish).
    pub fn open_for(&mut self, host: &str) {
        if self.host != host {
            *self = PublishPosit { host: host.to_owned(), ..Default::default() };
        }
        self.open = true;
        self.asked = false;
    }

    fn ask(&mut self, backend: &Backend, ctx: &egui::Context) {
        self.asked = true;
        let slot = self.view.clone();
        backend.query(Query::PositStatus { host: self.host.clone() }, ctx, move |r: Result<PositView, String>| {
            *slot.lock().unwrap() = Some(r);
        });
        // A publish already going (opened again mid-way) is shown as it is.
        let job = self.job.clone();
        backend.query(Query::PositJob { host: self.host.clone() }, ctx, move |r: Result<JobView, String>| {
            if let Ok(j) = r {
                if j.running || j.ok.is_some() {
                    *job.lock().unwrap() = Some(Ok(j));
                }
            }
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, backend: &Backend) {
        if self.handed_off && matches!(&*self.job.lock().unwrap(), Some(Err(_))) {
            self.handed_off = false;
            self.open = true;
        }
        if !self.open {
            return;
        }
        if !self.asked {
            self.ask(backend, ctx);
        }
        self.follow(ctx, backend);
        let mut open = true;
        egui::Window::new(format!("Publish to Posit Connect Cloud · {}", self.host))
            .id(egui::Id::new("publish-posit"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| self.body(ui, ctx, backend));
        self.open = open;
    }

    /// The job, every second while it runs; the records again once it ends.
    fn follow(&mut self, ctx: &egui::Context, backend: &Backend) {
        let running = matches!(&*self.job.lock().unwrap(), Some(Ok(j)) if j.running);
        let ended = matches!(&*self.job.lock().unwrap(), Some(Ok(j)) if !j.running && j.ok.is_some());
        let now = ctx.input(|i| i.time);
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            if now - self.job_at > 1.0 {
                self.job_at = now;
                let slot = self.job.clone();
                backend.query(Query::PositJob { host: self.host.clone() }, ctx, move |r: Result<JobView, String>| {
                    if let Ok(j) = r {
                        *slot.lock().unwrap() = Some(Ok(j));
                    }
                });
            }
        }
        if ended && !self.settled {
            self.settled = true;
            let slot = self.view.clone();
            backend.query(Query::PositStatus { host: self.host.clone() }, ctx, move |r: Result<PositView, String>| {
                *slot.lock().unwrap() = Some(r);
            });
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend) {
        // Outside ndexr, said before anything else (operator: "let user know
        // its external").
        note(ui, false, "Posit Connect Cloud is Posit's hosting, outside ndexr", "What you publish runs on Posit's servers, on your Posit account and plan, under Posit's terms. Cove runs Posit's own publishing tool (rsconnect) here and sends the files you tick.");
        ui.add_space(8.0);
        let v = match self.view.lock().unwrap().clone() {
            None => {
                ui.add(crate::ui::kit::spinner::Spinner::new());
                return;
            }
            Some(Err(e)) => {
                note(ui, false, "Could not look at the project", &e);
                return;
            }
            Some(Ok(v)) => v,
        };
        if self.picks.is_empty() {
            self.picks = v.files.clone();
            self.form = v.account.is_empty();
            if self.title.is_empty() {
                self.title = v.before.first().map(|b| b.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| self.host.split('.').next().unwrap_or(&self.host).to_owned());
            }
        }
        if v.kind.is_empty() {
            note(ui, false, "Not something Connect Cloud runs", &v.why_not);
            return;
        }
        let job = self.job.lock().unwrap().clone();
        let running = matches!(&job, Some(Ok(j)) if j.running);
        let label = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t).font(theme::display(13.5)).color(theme::text_strong()));
        };
        ui.horizontal(|ui| {
            label(ui, "Publishing");
            ui.label(RichText::new(&v.label).size(13.0).color(theme::text()));
        });
        ui.add_space(6.0);
        // The account.
        if self.form {
            label(ui, "Your Connect Cloud account");
            ui.add(egui::Label::new(RichText::new("A client ID and secret let Cove publish for you. Make them at login.posit.cloud, under Credentials; the secret is shown once. Cove keeps them as it keeps your other keys: in your AWS Secrets Manager when you are signed in to AWS, otherwise on this machine, readable only by you. Credentials and connections (the key at the top right) shows them.").size(12.5).color(theme::text())).wrap());
            ui.horizontal(|ui| {
                if ui.link("Make a credential ↗").clicked() {
                    crate::ui::kit::links::new_tab(ctx, CREDENTIALS_AT);
                }
                if ui.link("Your account's name ↗").clicked() {
                    crate::ui::kit::links::new_tab(ctx, WHOAMI_AT);
                }
            });
            let w = ui.available_width().min(420.0);
            ui.add(egui::TextEdit::singleline(&mut self.account).hint_text("account name").desired_width(w));
            ui.add(egui::TextEdit::singleline(&mut self.id).hint_text("client ID").desired_width(w));
            ui.add(egui::TextEdit::singleline(&mut self.secret).password(true).hint_text("client secret").desired_width(w));
            ui.horizontal(|ui| {
                let ready = !self.account.trim().is_empty() && !self.id.trim().is_empty() && !self.secret.trim().is_empty();
                if ui.add_enabled(ready, theme::primary_button("Keep")).clicked() {
                    let q = Query::PositAccount { account: self.account.trim().to_owned(), client_id: std::mem::take(&mut self.id), client_secret: std::mem::take(&mut self.secret) };
                    let (said, view, b2, c2, host) = (self.said.clone(), self.view.clone(), backend.clone(), ctx.clone(), self.host.clone());
                    backend.query(q, ctx, move |r: Result<String, String>| {
                        let ok = r.is_ok();
                        *said.lock().unwrap() = Some(r);
                        if ok {
                            b2.query(Query::PositStatus { host }, &c2, move |r: Result<PositView, String>| {
                                *view.lock().unwrap() = Some(r);
                            });
                        }
                    });
                    self.form = false;
                }
                if !v.account.is_empty() && ui.button("Cancel").clicked() {
                    self.form = false;
                }
            });
        } else {
            ui.horizontal(|ui| {
                label(ui, "Account");
                ui.label(RichText::new(&v.account).monospace().size(12.5).color(theme::text()));
                if ui.small_button("Change").clicked() {
                    self.form = true;
                    self.account = v.account.clone();
                }
                if ui.small_button(RichText::new("Forget").color(theme::alt())).on_hover_text("remove the kept credentials").clicked() {
                    let (view, b2, c2, host) = (self.view.clone(), backend.clone(), ctx.clone(), self.host.clone());
                    backend.query(Query::PositForget, ctx, move |_: Result<String, String>| {
                        b2.query(Query::PositStatus { host }, &c2, move |r: Result<PositView, String>| {
                            *view.lock().unwrap() = Some(r);
                        });
                    });
                    self.form = true;
                }
            });
        }
        if let Some(s) = self.said.lock().unwrap().clone() {
            let (t, c) = match s {
                Ok(t) => (t, theme::ok()),
                Err(e) => (e, theme::warn()),
            };
            ui.add(egui::Label::new(RichText::new(t).size(12.5).color(c)).wrap());
        }
        ui.add_space(8.0);
        // Where it went before: a Publish now replaces that content.
        if !v.before.is_empty() {
            label(ui, "Published before");
            for b in &v.before {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(if b.title.is_empty() { "untitled" } else { &b.title }).size(12.5).color(theme::text()));
                    if !b.url.is_empty() && ui.link(format!("{} ↗", b.url)).clicked() {
                        crate::ui::kit::links::new_tab(ctx, b.url.clone());
                    }
                });
            }
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            label(ui, "Title");
            ui.add_enabled(!running, egui::TextEdit::singleline(&mut self.title).desired_width(ui.available_width().min(360.0)));
        });
        ui.add_space(6.0);
        let ticked = self.picks.iter().filter(|(_, t)| *t).count();
        label(ui, &format!("Files · {ticked} of {}", self.picks.len()));
        egui::ScrollArea::vertical().id_salt("posit-files").max_height(170.0).show(ui, |ui| {
            for (path, on) in self.picks.iter_mut() {
                ui.add_enabled(!running, egui::Checkbox::new(on, RichText::new(path.as_str()).monospace().size(12.0)));
            }
        });
        ui.label(RichText::new("Hidden files (.cove, .git, .Renviron) and supporting_docs are never sent.").size(11.5).color(theme::text()));
        ui.add_space(8.0);
        let can = !v.account.is_empty() && !self.form && ticked > 0 && !self.title.trim().is_empty() && !running;
        let word = if running { "Publishing…" } else if v.before.is_empty() { "Publish" } else { "Republish" };
        if ui.add_enabled(can, theme::primary_button(word)).on_disabled_hover_text("keep an account, give it a title and tick a file").clicked() {
            let files: Vec<String> = self.picks.iter().filter(|(_, t)| *t).map(|(p, _)| p.clone()).collect();
            let slot = self.job.clone();
            *slot.lock().unwrap() = Some(Ok(JobView { what: "publish".into(), running: true, ..Default::default() }));
            self.settled = false;
            self.job_at = ctx.input(|i| i.time);
            crate::ui::learn::event("project.posit.publish", &self.host, &v.kind, "");
            backend.query(Query::PositPublish { host: self.host.clone(), title: self.title.trim().to_owned(), files }, ctx, move |r: Result<JobView, String>| {
                *slot.lock().unwrap() = Some(r);
            });
            // The dialog's work is done: it closes, and the publish is
            // followed in Background jobs with its whole log (operator,
            // 2026-12-04: "when we hit publish close out the modal").
            self.open = false;
            self.handed_off = true;
            crate::ui::background::show_job(ctx, &format!("posit {}", self.host));
        }
        // The log as it goes, and the address once it lands.
        match job {
            Some(Err(e)) => {
                ui.add_space(6.0);
                note(ui, false, "Not published", &e);
            }
            Some(Ok(j)) if !j.lines.is_empty() || j.running => {
                ui.add_space(6.0);
                if !j.running {
                    match (j.ok, landed(&j.lines)) {
                        (Some(true), Some(url)) => {
                            note(ui, true, "Published", &url);
                            if ui.add(theme::primary_button("Open on Posit ↗")).clicked() {
                                crate::ui::kit::links::new_tab(ctx, url);
                            }
                        }
                        (Some(true), None) => note(ui, true, "Published", "Posit has it; its address is in the log below."),
                        _ => note(ui, false, "Not published", "Posit's tool stopped; the log below says why."),
                    }
                }
                if ui.button(if j.running { "Follow it in Background jobs" } else { "Its log, in Background jobs" }).clicked() {
                    crate::ui::background::show_job(ctx, &format!("posit {}", self.host));
                }
            }
            _ => {}
        }
    }
}

/// The content's address from the tool's log: the last https address on
/// Posit's sharing domain, without the brackets rsconnect wraps it in.
pub fn landed(lines: &[String]) -> Option<String> {
    lines.iter().rev().flat_map(|l| l.split_whitespace().rev()).map(|w| w.trim_matches(|c: char| "<>()[]\"',.".contains(c))).find(|w| w.starts_with("https://") && w.contains("connect.posit.cloud") && !w.contains("://api.") && !w.contains("://login.")).map(str::to_owned)
}

fn note(ui: &mut egui::Ui, good: bool, head: &str, body: &str) {
    let c = if good { theme::ok() } else { theme::warn() };
    egui::Frame::new().fill(c.gamma_multiply(0.10)).stroke(egui::Stroke::new(1.0, c.gamma_multiply(0.5))).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(head).size(13.5).color(theme::text_strong()));
        if !body.is_empty() {
            ui.add(egui::Label::new(RichText::new(body).size(12.5).color(theme::text())).wrap());
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_address_is_found_in_the_log() {
        let lines = ["Successfully deployed to <https://019a-abc.share.connect.posit.cloud/>".to_owned()];
        assert_eq!(super::landed(&lines).as_deref(), Some("https://019a-abc.share.connect.posit.cloud/"));
        assert_eq!(super::landed(&["calling https://api.connect.posit.cloud/v1".to_owned()]), None);
    }
}
