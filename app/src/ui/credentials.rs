//! Credentials (operator, 2026-11-29: "credential management must be done
//! through either ndexr secret manager through aws or user's aws secret
//! manager"; "integrate okta login and okta aws credential short leved auth
//! tokens"): sign in to the person's own AWS with Okta, through IAM Identity
//! Center or directly, or with a profile on this computer. Then keep the
//! Claude and OpenAI keys in their Secrets Manager, and run Claude on
//! Bedrock. The machine side is host/secrets.rs; nothing drawn here holds a
//! secret once it is sent.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{AwsLogin, AwsSetup, AwsView, Query};
use crate::backend::Backend;
use crate::ui::kit::theme::{self, State};

type Slot<T> = Arc<Mutex<Option<T>>>;

/// The three ways in, in the order they are offered.
const WAYS: [(&str, &str); 3] = [
    ("Okta · IAM Identity Center", "Your company signs in to AWS through Okta at an AWS access portal (https://<name>.awsapps.com/start)."),
    ("Okta · directly", "An Okta app your admins set up for AWS, and an IAM role that trusts Okta."),
    ("An AWS profile here", "A profile already in ~/.aws/config: SSO, a credential process, or keys."),
];

#[derive(Default)]
pub struct Credentials {
    pub open: bool,
    view: Slot<Result<AwsView, String>>,
    asked: bool,
    busy: Arc<Mutex<Option<&'static str>>>,
    err: Slot<String>,
    /// What is being edited, filled from the saved setup once.
    draft: Option<AwsSetup>,
    way: usize,
    ic: [String; 4],
    okta: [String; 4],
    profile: String,
    /// A key being pasted, per kind (KINDS order); Posit's is its secret.
    paste: [String; 3],
    /// Posit Connect Cloud's account name and client ID, beside its secret.
    posit: [String; 2],
    polled: f64,
    /// The step shown at the right (0 sign in, 1 keys, 2 Bedrock).
    step: usize,
}

/// What a step does to the window: a query to ask, what it is called while
/// it runs, and one to ask after it.
type Act = Option<(Query, &'static str, Option<Query>)>;

impl Credentials {
    fn ask(&mut self, q: Query, doing: &'static str, then: Option<Query>, backend: &Backend, ctx: &egui::Context) {
        *self.busy.lock().unwrap() = Some(doing);
        *self.err.lock().unwrap() = None;
        let (view, busy, err, b2, c2) = (self.view.clone(), self.busy.clone(), self.err.clone(), backend.clone(), ctx.clone());
        backend.query(q, ctx, move |r: Result<AwsView, String>| match (r, then) {
            (Ok(v), Some(next)) => {
                *view.lock().unwrap() = Some(Ok(v));
                let (view, busy, err) = (view.clone(), busy.clone(), err.clone());
                b2.query(next, &c2, move |r: Result<AwsView, String>| {
                    match r {
                        Ok(v) => *view.lock().unwrap() = Some(Ok(v)),
                        Err(e) => *err.lock().unwrap() = Some(e),
                    }
                    *busy.lock().unwrap() = None;
                });
            }
            (Ok(v), None) => {
                *view.lock().unwrap() = Some(Ok(v));
                *busy.lock().unwrap() = None;
            }
            (Err(e), _) => {
                *err.lock().unwrap() = Some(e);
                *busy.lock().unwrap() = None;
            }
        });
    }

    fn refresh(&self, backend: &Backend, ctx: &egui::Context) {
        let slot = self.view.clone();
        backend.query(Query::AwsStatus, ctx, move |r: Result<AwsView, String>| *slot.lock().unwrap() = Some(r));
    }

    pub fn show(&mut self, ctx: &egui::Context, backend: &Backend) {
        if !self.open {
            self.asked = false;
            return;
        }
        let mut open = true;
        egui::Window::new("Credentials and connections")
            .id(egui::Id::new("cove-credentials"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(780.0)
            .min_width(380.0)
            .frame(egui::Frame::window(&ctx.global_style()).fill(theme::bg()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(12).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                // Never shrunk to its spinner: the same size loading and loaded.
                // auto_shrink kept the height to the content, so while it loaded
                // it was a title and a spinner, too small for app.rs to count as
                // a dialog, and the App pane's site was drawn over it (operator
                // screenshot, 2026-12-07: "things still seem to show up behind
                // this"). A fixed height, whatever is in it.
                let h = (ctx.content_rect().height() - 140.0).clamp(240.0, 640.0);
                ui.set_min_height(h);
                ui.set_width(ui.available_width().min(760.0));
                self.body(ui, ctx, backend, h);
            });
        if !open {
            self.open = false;
            self.asked = false;
            self.paste = Default::default();
        }
    }

    fn fill_draft(&mut self, s: &AwsSetup) {
        self.draft = Some(s.clone());
        match &s.login {
            AwsLogin::IdentityCenter { start_url, sso_region, account_id, role } => {
                self.way = 0;
                self.ic = [start_url.clone(), sso_region.clone(), account_id.clone(), role.clone()];
            }
            AwsLogin::Okta { domain, client_id, auth_server, role_arn } => {
                self.way = 1;
                self.okta = [domain.clone(), client_id.clone(), auth_server.clone(), role_arn.clone()];
            }
            AwsLogin::Profile { name } => {
                self.way = 2;
                self.profile = name.clone();
            }
            AwsLogin::None => {}
        }
    }

    fn login(&self) -> AwsLogin {
        let [a, b, c, d] = match self.way {
            0 => self.ic.clone(),
            1 => self.okta.clone(),
            _ => return AwsLogin::Profile { name: self.profile.clone() },
        };
        if self.way == 0 {
            AwsLogin::IdentityCenter { start_url: a, sso_region: b, account_id: c, role: d }
        } else {
            AwsLogin::Okta { domain: a, client_id: b, auth_server: c, role_arn: d }
        }
    }

    /// Ask once where the AWS sign-in stands, without drawing anything.
    pub fn look(&mut self, backend: &Backend, ctx: &egui::Context) {
        if !self.asked {
            self.asked = true;
            self.draft = None;
            self.refresh(backend, ctx);
        }
    }

    /// None while asking; then the sign-in Bedrock turns would use, in
    /// words, or None when there is none.
    pub fn signed_in(&self) -> Option<Option<String>> {
        match self.view.lock().unwrap().as_ref()? {
            Ok(v) => Some(match &v.setup.login {
                AwsLogin::None => None,
                AwsLogin::Profile { name } => Some(format!("profile {name}")),
                AwsLogin::IdentityCenter { .. } => Some("Okta · IAM Identity Center".to_owned()),
                AwsLogin::Okta { .. } => Some("Okta".to_owned()),
            }),
            Err(_) => Some(None),
        }
    }

    pub fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, h: f32) {
        let top = ui.cursor().top();
        self.look(backend, ctx);
        let busy = *self.busy.lock().unwrap();
        let v = match self.view.lock().unwrap().clone() {
            None => {
                ui.add(crate::ui::kit::spinner::Spinner::new());
                return;
            }
            Some(Err(e)) => {
                status(ui, Mark::Bad, "Could not ask this computer about AWS", &e);
                return;
            }
            Some(Ok(v)) => v,
        };
        if self.draft.is_none() {
            self.fill_draft(&v.setup);
            // Signed in already: the keys are what one comes for.
            self.step = usize::from(v.signed_in);
        }
        // A sign-in waiting on the person: ask again every two seconds.
        let now = ctx.input(|i| i.time);
        if v.pending.is_some() && busy.is_none() && now - self.polled > 2.0 {
            self.polled = now;
            self.refresh(backend, ctx);
        }
        if v.pending.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        ui.add(egui::Label::new(RichText::new("Your keys are kept in your own AWS Secrets Manager. Cove signs in to AWS with short-lived keys from Okta or your AWS profile, and keeps no secret on this computer.").size(13.0).color(theme::text())).wrap());
        ui.add_space(10.0);
        if v.cli.is_empty() {
            status(ui, Mark::Bad, "✕ The AWS CLI is not on this computer", "Cove signs in to AWS through it. Install it, then open this window again.");
            if ui.link("Install the AWS CLI ↗").clicked() {
                crate::ui::kit::links::new_tab(ctx, "https://docs.aws.amazon.com/cli/latest/userguide/getting-started-install.html");
            }
            return;
        }
        let mut act: Option<(Query, &'static str, Option<Query>)> = None;
        // Where it stands.
        if let Some(p) = &v.pending {
            status(ui, Mark::Wait, "… Waiting for you to approve the sign-in", "Open the sign-in page, sign in with Okta, and check the code matches.");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.code).font(theme::display(24.0)).color(theme::text_strong()));
                ui.add_space(12.0);
                if ui.add(theme::primary_button("Open the sign-in page")).clicked() {
                    crate::ui::kit::links::new_tab(ctx, &p.url);
                }
            });
        } else if v.signed_in {
            let mins = v.expires_in / 60;
            let renew = if v.expires_in == 0 { "Its keys renew themselves.".to_owned() } else { format!("Its keys last {mins} more minutes, and are renewed while the sign-in lasts.") };
            status(ui, Mark::Good, &format!("✓ Signed in to AWS · account {}", v.account), &format!("{}\n{renew}", v.who));
        } else if v.setup.login == AwsLogin::None {
            status(ui, Mark::Bad, "✕ No AWS sign-in yet", "Choose how you sign in to AWS in step 1.");
        } else {
            status(ui, Mark::Bad, "✕ Not signed in to AWS", &v.error);
        }
        ui.add_space(12.0);

        // The steps as a sidebar, the chosen one at the right: stacked in one
        // scroll, steps 2 and 3 sat below the fold and nothing said they were
        // there (referral #1030; operator, 2026-12-04: "make them a sidebar in
        // the credentials to find them instead of scroll").
        let steps = [("Sign in to AWS", v.signed_in), ("Keys and connections", v.secrets.iter().all(|r| r.stored)), ("Amazon Bedrock", !v.setup.bedrock_model.is_empty())];
        // The room under the header; min_rect already spans the window's set height.
        let left = (h - (ui.cursor().top() - top)).max(200.0);
        let wide = ui.available_width() >= 560.0;
        let body = |me: &mut Self, ui: &mut egui::Ui, act: &mut Act| {
            egui::ScrollArea::vertical().id_salt("credentials-step").max_height(left).auto_shrink([false, false]).show(ui, |ui| me.step_body(ui, &v, busy, act));
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    for (i, (title, done)) in steps.iter().enumerate() {
                        if step_tab(ui, i, title, *done, self.step == i, 200.0).clicked() {
                            self.step = i;
                        }
                    }
                });
                ui.add_space(16.0);
                ui.vertical(|ui| body(self, ui, &mut act));
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                for (i, (title, done)) in steps.iter().enumerate() {
                    if step_tab(ui, i, title, *done, self.step == i, 170.0).clicked() {
                        self.step = i;
                    }
                }
            });
            ui.add_space(8.0);
            body(self, ui, &mut act);
        }
        if let Some((q, doing, then)) = act {
            self.ask(q, doing, then, backend, ctx);
        }
    }

    /// The chosen step, and the note the last action left.
    fn step_body(&mut self, ui: &mut egui::Ui, v: &AwsView, busy: Option<&'static str>, act: &mut Act) {
        if self.step == 0 {
            // 1. The sign-in.
            section(ui, 1, "Sign in to AWS", v.signed_in);
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (i, (name, _)) in WAYS.iter().enumerate() {
                        // Picked: ticked and bold, not only filled.
                        let on = self.way == i;
                        let text = if on { RichText::new(format!("✓ {name}")).font(theme::display(12.5)).color(theme::text_strong()) } else { RichText::new(*name).size(12.5).color(theme::text()) };
                        if ui.selectable_label(on, text).clicked() {
                            self.way = i;
                        }
                    }
                });
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(WAYS[self.way].1).size(12.5).color(theme::text())).wrap());
                ui.add_space(8.0);
                let draft = self.draft.get_or_insert_with(Default::default);
                fields(ui, "aws-login", |ui, w| {
                    let field = |ui: &mut egui::Ui, label: &str, v: &mut String, hint: &str| row(ui, label, |ui| { ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(w)); });
                    match self.way {
                        0 => {
                            let [a, b, c, d] = &mut self.ic;
                            field(ui, "Access portal URL", a, "https://acme.awsapps.com/start");
                            field(ui, "Portal region", b, "us-east-1");
                            field(ui, "AWS account id", c, "123456789012");
                            field(ui, "Role", d, "Developer (permission set)");
                        }
                        1 => {
                            let [a, b, c, d] = &mut self.okta;
                            field(ui, "Okta domain", a, "acme.okta.com");
                            field(ui, "App client id", b, "0oa…");
                            field(ui, "Auth server", c, "blank = the org server, or default");
                            field(ui, "IAM role ARN", d, "arn:aws:iam::123456789012:role/Cove");
                        }
                        _ => {
                            row(ui, "Profile", |ui| {
                                egui::ComboBox::from_id_salt("aws-profile").width(w).selected_text(if self.profile.is_empty() { "pick one" } else { &self.profile }).show_ui(ui, |ui| {
                                    for p in &v.profiles {
                                        ui.selectable_value(&mut self.profile, p.clone(), p);
                                    }
                                });
                            });
                            if v.profiles.is_empty() {
                                row(ui, "", |ui| {
                                    ui.label(RichText::new("No profiles in ~/.aws/config yet: aws configure sso makes one.").size(12.5).color(theme::text()));
                                });
                            }
                        }
                    }
                    field(ui, "Region", &mut draft.region, "us-east-1");
                    field(ui, "Secret names start", &mut draft.prefix, "cove/");
                });
                let mut setup = draft.clone();
                setup.login = self.login();
                actions(ui, |ui| {
                    let word = if busy == Some("sign in") { "Signing in…" } else if self.way == 2 { "Use this profile" } else { "Save and sign in" };
                    if ui.add_enabled(busy.is_none(), theme::primary_button(word)).clicked() {
                        // A profile may already be signed in; an Identity Center or
                        // Okta one always asks.
                        let then = (self.way != 2).then_some(Query::AwsSignIn);
                        *act = Some((Query::AwsSave { setup: setup.clone() }, "sign in", then));
                    }
                    if self.way == 2 && !v.signed_in && v.setup.login != AwsLogin::None && ui.add_enabled(busy.is_none(), egui::Button::new("Sign in with AWS SSO")).clicked() {
                        *act = Some((Query::AwsSignIn, "sign in", None));
                    }
                    if (v.signed_in || v.pending.is_some()) && ui.add_enabled(busy.is_none(), egui::Button::new("Sign out").frame(false)).clicked() {
                        *act = Some((Query::AwsSignOut, "sign out", None));
                    }
                });
            });
        }

        // 2. The kept keys: a card each, its state as a mark and words.
        if self.step == 1 {
            section(ui, 2, "Keys and connections", v.secrets.iter().all(|r| r.stored));
            if !v.signed_in {
                ui.label(RichText::new("Sign in to AWS in step 1, then paste a key here to keep it.").size(13.0).color(theme::text_strong()));
                ui.add_space(4.0);
            }
            for (i, row_) in v.secrets.iter().enumerate() {
                let (name, what, hint) = match row_.kind.as_str() {
                    "claude" => ("Claude", "the agent, on Anthropic", "sk-ant-oat… or sk-ant-api…"),
                    "posit" => ("Posit Connect Cloud", "Publish", "client secret"),
                    _ => ("OpenAI", "Codex and Assist", "sk-…"),
                };
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).font(theme::display(14.0)).color(theme::text_strong()));
                        ui.label(RichText::new(format!("· {what}")).size(12.5).color(theme::text()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if row_.stored {
                                theme::state_mark(ui, State::Good, "kept");
                            } else {
                                theme::state_mark(ui, State::Idle, "not kept");
                            }
                        });
                    });
                    let place = if row_.stored { format!("{} · {}", row_.masked, row_.name) } else { format!("kept as {}", row_.name) };
                    ui.label(RichText::new(place).monospace().size(11.5).color(theme::text()));
                    if !v.signed_in {
                        return;
                    }
                    ui.add_space(8.0);
                    // Posit is three values (login.posit.cloud/identity/credentials,
                    // and the account connect.posit.cloud/whoami names).
                    let posit = row_.kind == "posit";
                    ui.add_enabled_ui(busy.is_none(), |ui| {
                        fields(ui, ("key", i), |ui, w| {
                            if posit {
                                row(ui, "Account", |ui| { ui.add(egui::TextEdit::singleline(&mut self.posit[0]).hint_text("as connect.posit.cloud names it").desired_width(w)); });
                                row(ui, "Client ID", |ui| { ui.add(egui::TextEdit::singleline(&mut self.posit[1]).hint_text("from login.posit.cloud › Credentials").desired_width(w)); });
                            }
                            row(ui, if posit { "Client secret" } else { "Key" }, |ui| { ui.add(egui::TextEdit::singleline(&mut self.paste[i]).password(true).hint_text(hint).desired_width(w)); });
                        });
                        actions(ui, |ui| {
                            let ok = !self.paste[i].trim().is_empty() && (!posit || self.posit.iter().all(|f| !f.trim().is_empty()));
                            let word = if busy == Some("store") { "Checking…" } else if row_.stored { "Replace" } else { "Check and keep" };
                            if ui.add_enabled(ok, theme::primary_button(word)).clicked() {
                                let value = if posit {
                                    let [a, b] = std::mem::take(&mut self.posit);
                                    serde_json::json!({ "account": a, "client_id": b, "client_secret": std::mem::take(&mut self.paste[i]) }).to_string()
                                } else {
                                    std::mem::take(&mut self.paste[i])
                                };
                                *act = Some((Query::SecretPut { kind: row_.kind.clone(), value }, "store", None));
                            }
                            if row_.stored && ui.add(egui::Button::new(RichText::new("Remove").color(theme::alt())).frame(false)).clicked() {
                                *act = Some((Query::SecretRemove { kind: row_.kind.clone() }, "remove", None));
                            }
                            if row_.on_disk && ui.add(egui::Button::new("Move the key on this computer into AWS").frame(false)).on_hover_text("It is kept, read back, and only then the file on this computer is deleted").clicked() {
                                *act = Some((Query::SecretMove { kind: row_.kind.clone() }, "move", None));
                            }
                        });
                    });
                });
            }
        }
        // 3. Bedrock, and AWS for the agent.
        if self.step == 2 {
            let login = if v.setup.login == AwsLogin::None { self.login() } else { v.setup.login.clone() };
            let draft = self.draft.get_or_insert_with(Default::default);
            section(ui, 3, "Amazon Bedrock", !v.setup.bedrock_model.is_empty());
            let mut save = None;
            card(ui, |ui| {
                ui.add(egui::Label::new(RichText::new("Claude runs on your Bedrock with these AWS keys when you give the model id your account has enabled. Blank runs Claude on Anthropic.").size(12.5).color(theme::text())).wrap());
                ui.add_space(8.0);
                fields(ui, "bedrock", |ui, w| {
                    row(ui, "Model id", |ui| { ui.add(egui::TextEdit::singleline(&mut draft.bedrock_model).hint_text("us.anthropic.claude-sonnet-…").desired_width(w)); });
                });
                ui.add_space(4.0);
                ui.checkbox(&mut draft.agents_use_aws, "Agents get my AWS keys too (terminals always do)");
                if !draft.bedrock_model.trim().is_empty() {
                    ui.label(RichText::new("On Bedrock the agent runs with your AWS keys, so it can use AWS.").size(12.5).color(theme::text()));
                }
                let mut setup = draft.clone();
                setup.login = login;
                let changed = setup.bedrock_model.trim() != v.setup.bedrock_model || setup.agents_use_aws != v.setup.agents_use_aws;
                if changed {
                    actions(ui, |ui| {
                        if ui.add_enabled(busy.is_none(), theme::primary_button("Save")).clicked() {
                            save = Some(setup);
                        }
                    });
                }
            });
            if let Some(setup) = save {
                *act = Some((Query::AwsSave { setup }, "save", None));
            }
        }

        let note = self.err.lock().unwrap().clone().map(|e| (e, Mark::Bad)).or_else(|| (!v.note.is_empty()).then(|| (v.note.clone(), Mark::Good)));
        if let Some((t, m)) = note {
            ui.add_space(8.0);
            let c = if m == Mark::Bad { theme::warn() } else { theme::ok() };
            ui.add(egui::Label::new(RichText::new(format!("{} {t}", if m == Mark::Bad { "✕" } else { "✓" })).size(12.5).color(c)).wrap());
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mark {
    Good,
    Wait,
    Bad,
}

/// A state box: the glyph and the words say it, the colour only repeats it.
fn status(ui: &mut egui::Ui, m: Mark, head: &str, body: &str) {
    let c = match m {
        Mark::Good => theme::ok(),
        Mark::Wait => theme::amber(),
        Mark::Bad => theme::warn(),
    };
    egui::Frame::new().fill(c.gamma_multiply(0.10)).stroke(egui::Stroke::new(1.0, c.gamma_multiply(0.5))).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(head).size(13.5).color(theme::text_strong()));
        if !body.is_empty() {
            ui.add(egui::Label::new(RichText::new(body).size(12.5).color(theme::text())).wrap());
        }
    });
}

/// A step's heading: its number in a ring, its title, and "done" with a tick
/// once it is - words, never a colour alone.
fn section(ui: &mut egui::Ui, n: u32, title: &str, done: bool) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter().circle_stroke(r.center(), 10.0, egui::Stroke::new(1.5, theme::text_strong()));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(12.0), theme::text_strong());
        ui.label(RichText::new(title).font(theme::display(15.0)).color(theme::text_strong()));
        if done {
            ui.label(RichText::new("✓ done").size(12.5).color(theme::text_strong()));
        }
    });
    ui.add_space(6.0);
}

/// A step in the sidebar: its number in a ring, its title, and "✓ done"
/// under it once it is. The chosen one is bold with a bar at its left - a
/// shape and weight, never a colour alone.
fn step_tab(ui: &mut egui::Ui, i: usize, title: &str, done: bool, on: bool, w: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 48.0), egui::Sense::click());
    let p = ui.painter();
    if on || resp.hovered() {
        p.rect_filled(r, 8.0, if on { theme::surface() } else { theme::surface().gamma_multiply(0.6) });
    }
    if on {
        p.rect_filled(egui::Rect::from_min_size(r.min + egui::vec2(0.0, 8.0), egui::vec2(3.0, r.height() - 16.0)), 2.0, theme::text_strong());
    }
    let c = egui::pos2(r.left() + 22.0, r.center().y);
    p.circle_stroke(c, 10.0, egui::Stroke::new(if on { 2.0 } else { 1.2 }, theme::text_strong()));
    p.text(c, egui::Align2::CENTER_CENTER, (i + 1).to_string(), egui::FontId::proportional(12.0), theme::text_strong());
    let x = r.left() + 40.0;
    let font = if on { theme::display(13.5) } else { egui::FontId::proportional(13.0) };
    let y = if done { r.center().y - 8.0 } else { r.center().y };
    p.text(egui::pos2(x, y), egui::Align2::LEFT_CENTER, title, font, if on { theme::text_strong() } else { theme::text() });
    if done {
        p.text(egui::pos2(x, r.center().y + 9.0), egui::Align2::LEFT_CENTER, "✓ done", egui::FontId::proportional(11.5), theme::text());
    }
    ui.add_space(4.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One group of controls on the surface colour.
fn card(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(10).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    ui.add_space(8.0);
}

const LABEL_W: f32 = 120.0;

/// Labelled fields in two columns, every field the same width: the room the
/// card leaves right of the labels.
fn fields(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, body: impl FnOnce(&mut egui::Ui, f32)) {
    let w = (ui.available_width() - LABEL_W - 12.0).max(160.0);
    egui::Grid::new(egui::Id::new(("credentials-fields", id))).num_columns(2).spacing([12.0, 8.0]).min_col_width(LABEL_W).show(ui, |ui| body(ui, w));
}

fn row(ui: &mut egui::Ui, label: &str, input: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(label).size(12.5).color(theme::text_strong()));
    input(ui);
    ui.end_row();
}

/// A card's buttons, at its right: the one primary first from the right.
fn actions(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    // One row high: right_to_left alone takes the height left, and in a step
    // that fills the window the buttons sat halfway down it.
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        body(ui);
    });
}
