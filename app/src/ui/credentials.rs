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
use crate::ui::kit::theme;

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
}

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
        egui::Window::new("Credentials")
            .id(egui::Id::new("cove-credentials"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 120.0).show(ui, |ui| self.body(ui, ctx, backend));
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

    pub fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend) {
        self.look(backend, ctx);
        let busy = *self.busy.lock().unwrap();
        let v = match self.view.lock().unwrap().clone() {
            None => {
                ui.spinner();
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
        ui.add(egui::Label::new(RichText::new("Your AI keys are kept in your own AWS Secrets Manager. Cove signs in to AWS with short-lived keys from Okta or your AWS profile, and keeps no secret on this computer.").size(13.0).color(theme::text())).wrap());
        ui.add_space(8.0);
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
            status(ui, Mark::Bad, "✕ No AWS sign-in yet", "Choose how you sign in to AWS below.");
        } else {
            status(ui, Mark::Bad, "✕ Not signed in to AWS", &v.error);
        }
        ui.add_space(12.0);

        // 1. The sign-in.
        ui.label(RichText::new("1 · How you sign in to AWS").font(theme::display(13.5)).color(theme::text_strong()));
        ui.add_space(4.0);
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
        ui.add(egui::Label::new(RichText::new(WAYS[self.way].1).size(12.5).color(theme::text())).wrap());
        ui.add_space(4.0);
        let draft = self.draft.get_or_insert_with(Default::default);
        egui::Grid::new("aws-login").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            let field = |ui: &mut egui::Ui, label: &str, v: &mut String, hint: &str| {
                ui.label(RichText::new(label).size(12.5).color(theme::text_strong()));
                ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(330.0));
                ui.end_row();
            };
            match self.way {
                0 => {
                    let [a, b, c, d] = &mut self.ic;
                    field(ui, "Access portal URL", a, "https://acme.awsapps.com/start");
                    field(ui, "Portal region", b, "us-east-1");
                    field(ui, "AWS account id", c, "123456789012");
                    field(ui, "Role (permission set)", d, "Developer");
                }
                1 => {
                    let [a, b, c, d] = &mut self.okta;
                    field(ui, "Okta domain", a, "acme.okta.com");
                    field(ui, "App client id", b, "0oa…");
                    field(ui, "Auth server", c, "blank = the org server, or default");
                    field(ui, "IAM role ARN", d, "arn:aws:iam::123456789012:role/Cove");
                }
                _ => {
                    ui.label(RichText::new("Profile").size(12.5).color(theme::text_strong()));
                    egui::ComboBox::from_id_salt("aws-profile").selected_text(if self.profile.is_empty() { "pick one" } else { &self.profile }).show_ui(ui, |ui| {
                        for p in &v.profiles {
                            ui.selectable_value(&mut self.profile, p.clone(), p);
                        }
                    });
                    ui.end_row();
                    if v.profiles.is_empty() {
                        ui.label("");
                        ui.label(RichText::new("No profiles in ~/.aws/config yet: aws configure sso makes one.").size(12.5).color(theme::text()));
                        ui.end_row();
                    }
                }
            }
            field(ui, "Region", &mut draft.region, "us-east-1");
            field(ui, "Secret names start", &mut draft.prefix, "cove/");
        });
        ui.add_space(6.0);
        let mut setup = draft.clone();
        setup.login = self.login();
        ui.horizontal(|ui| {
            let word = if busy == Some("sign in") { "Signing in…" } else if self.way == 2 { "Use this profile" } else { "Save and sign in" };
            if ui.add_enabled(busy.is_none(), theme::primary_button(word)).clicked() {
                // A profile may already be signed in; an Identity Center or
                // Okta one always asks.
                let then = (self.way != 2).then_some(Query::AwsSignIn);
                act = Some((Query::AwsSave { setup: setup.clone() }, "sign in", then));
            }
            if self.way == 2 && !v.signed_in && v.setup.login != AwsLogin::None && ui.add_enabled(busy.is_none(), egui::Button::new("Sign in with AWS SSO")).clicked() {
                act = Some((Query::AwsSignIn, "sign in", None));
            }
            if (v.signed_in || v.pending.is_some()) && ui.add_enabled(busy.is_none(), egui::Button::new("Sign out")).clicked() {
                act = Some((Query::AwsSignOut, "sign out", None));
            }
        });
        ui.add_space(12.0);

        // 2. The kept keys.
        ui.label(RichText::new("2 · Keys kept in your Secrets Manager").font(theme::display(13.5)).color(theme::text_strong()));
        if !v.signed_in {
            ui.label(RichText::new("Sign in to AWS first.").size(12.5).color(theme::text()));
        }
        for (i, row) in v.secrets.iter().enumerate() {
            let (name, hint) = match row.kind.as_str() {
                "claude" => ("Claude", "sk-ant-oat… or sk-ant-api…"),
                "posit" => ("Posit Connect Cloud", "client secret"),
                _ => ("OpenAI", "sk-…"),
            };
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).font(theme::display(13.0)).color(theme::text_strong()));
                if row.stored {
                    ui.label(RichText::new(format!("✓ Kept · {} · {}", row.masked, row.name)).size(12.5).color(theme::text_strong()));
                } else {
                    ui.label(RichText::new(format!("✕ Not kept · would be {}", row.name)).size(12.5).color(theme::text()));
                }
            });
            ui.add_enabled_ui(v.signed_in && busy.is_none(), |ui| {
                // Posit is three values (login.posit.cloud/identity/credentials,
                // and the account connect.posit.cloud/whoami names).
                let posit = row.kind == "posit";
                if posit {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.posit[0]).hint_text("account name").desired_width(140.0));
                        ui.add(egui::TextEdit::singleline(&mut self.posit[1]).hint_text("client ID").desired_width(200.0));
                    });
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.paste[i]).password(true).hint_text(hint).desired_width(300.0));
                    let ok = !self.paste[i].trim().is_empty() && (!posit || self.posit.iter().all(|f| !f.trim().is_empty()));
                    if ui.add_enabled(ok, egui::Button::new(if busy == Some("store") { "Checking…" } else if row.stored { "Replace" } else { "Check and keep" })).clicked() {
                        let value = if posit {
                            let [a, b] = std::mem::take(&mut self.posit);
                            serde_json::json!({ "account": a, "client_id": b, "client_secret": std::mem::take(&mut self.paste[i]) }).to_string()
                        } else {
                            std::mem::take(&mut self.paste[i])
                        };
                        act = Some((Query::SecretPut { kind: row.kind.clone(), value }, "store", None));
                    }
                    if row.stored && ui.button(RichText::new("Remove").color(theme::alt())).clicked() {
                        act = Some((Query::SecretRemove { kind: row.kind.clone() }, "remove", None));
                    }
                });
                if row.on_disk && ui.button(format!("Move the {name} key on this computer into AWS")).on_hover_text("It is kept, read back, and only then the file on this computer is deleted").clicked() {
                    act = Some((Query::SecretMove { kind: row.kind.clone() }, "move", None));
                }
            });
        }
        ui.add_space(12.0);

        // 3. Bedrock, and AWS for the agent.
        ui.label(RichText::new("3 · Amazon Bedrock").font(theme::display(13.5)).color(theme::text_strong()));
        ui.add(egui::Label::new(RichText::new("Claude can run on your Bedrock with these AWS keys: give the model id your account has enabled. Blank runs Claude on Anthropic.").size(12.5).color(theme::text())).wrap());
        let draft = self.draft.get_or_insert_with(Default::default);
        ui.add(egui::TextEdit::singleline(&mut draft.bedrock_model).hint_text("us.anthropic.claude-sonnet-… (Bedrock model id)").desired_width(420.0));
        ui.checkbox(&mut draft.agents_use_aws, "Agents get my AWS keys too (terminals always do)");
        if !draft.bedrock_model.trim().is_empty() {
            ui.label(RichText::new("On Bedrock the agent runs with your AWS keys, so it can use AWS.").size(12.5).color(theme::text()));
        }
        let mut setup = draft.clone();
        setup.login = if v.setup.login == AwsLogin::None { self.login() } else { v.setup.login.clone() };
        let changed = setup.bedrock_model.trim() != v.setup.bedrock_model || setup.agents_use_aws != v.setup.agents_use_aws;
        if ui.add_enabled(changed && busy.is_none(), egui::Button::new("Save")).clicked() {
            act = Some((Query::AwsSave { setup }, "save", None));
        }

        let note = self.err.lock().unwrap().clone().map(|e| (e, Mark::Bad)).or_else(|| (!v.note.is_empty()).then(|| (v.note.clone(), Mark::Good)));
        if let Some((t, m)) = note {
            ui.add_space(8.0);
            let c = if m == Mark::Bad { theme::warn() } else { theme::ok() };
            ui.add(egui::Label::new(RichText::new(format!("{} {t}", if m == Mark::Bad { "✕" } else { "✓" })).size(12.5).color(c)).wrap());
        }
        if let Some((q, doing, then)) = act {
            self.ask(q, doing, then, backend, ctx);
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
