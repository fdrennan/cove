//! The module picker: the environment (an env/ set) first, then any of the
//! stack's modules layered on it, as one space-separated list the way Lmod
//! loads them ("env/r4.6_py3.13-release GDAL/3.10.0"). Project settings,
//! Global Options and the Jobs tab's form all pick with it.

use eframe::egui::{self, RichText};

use crate::api::Modules;
use crate::ui::kit::theme;

/// The module picker - the toolbar's and Global Options' alike: env/ modules
/// first (R + Python + a site library), then R-only and Python-only ones.
/// The environment: an env/ set - R and Python together, R alone or Python
/// alone, or a purpose set - that has a package library (host.rs `modules`).
/// Operator, 2026-10-15: "user should be able to select any of the lmod
/// modules but must have an R/py env combo": the env is the base, and any
/// other module layers on it (`extra_menu`). `current` is the module list
/// the kernels load, the env first; this picks only that first name. A bare
/// R/ or Python/ is not a base any more - it lacks the set's packages - and
/// "none" is offered only where the stack has no env at all.
pub fn module_menu(ui: &mut egui::Ui, salt: &str, current: &mut String, modules: &Option<Modules>, width: f32) {
    const NONE: &str = "none - R and python3 on PATH";
    let (base, extra) = split_modules(current);
    let mut pick = base.clone();
    let shown = if base.is_empty() { NONE.to_owned() } else { base.clone() };
    egui::ComboBox::from_id_salt(salt).width(width).height(420.0).selected_text(RichText::new(shown).monospace().size(12.0)).show_ui(ui, |ui| {
        match modules {
            None => {
                ui.add(crate::ui::kit::spinner::Spinner::new());
            }
            Some(m) => {
                let group = |ui: &mut egui::Ui, title: &str, names: Vec<&String>, pick: &mut String| {
                    if names.is_empty() {
                        return;
                    }
                    ui.label(RichText::new(title).size(10.5).color(theme::hush()));
                    for name in names {
                        ui.selectable_value(pick, name.clone(), RichText::new(name).monospace());
                    }
                };
                let of = |p: &dyn Fn(&str) -> bool| m.env.iter().filter(|n| p(n.as_str())).collect::<Vec<_>>();
                let combo = |n: &str| n.contains("_py");
                let r_only = |n: &str| n.starts_with("env/R/");
                let py_only = |n: &str| n.starts_with("env/Python/");
                let rs_only = |n: &str| n.starts_with("env/Rust/");
                // Environments, their own layer: one language's set each, or
                // composed of an R and a Python one (operator, 2026-10-18).
                group(ui, "Composed environments · R + Python", of(&combo), &mut pick);
                group(ui, "R environments", of(&r_only), &mut pick);
                group(ui, "Python environments", of(&py_only), &mut pick);
                group(ui, "Rust environments", of(&rs_only), &mut pick);
                group(ui, "Purpose sets", of(&|n| !combo(n) && !r_only(n) && !py_only(n) && !rs_only(n)), &mut pick);
                if m.env.is_empty() {
                    ui.label(RichText::new(if m.source.is_empty() { "no env/ set with a package library on this machine" } else { &m.source }).size(11.0).color(theme::warn()));
                    ui.separator();
                    ui.selectable_value(&mut pick, String::new(), RichText::new(NONE).monospace());
                }
            }
        }
    });
    if pick != base {
        *current = join_modules(&pick, &extra);
    }
}

/// The env first, then what layers on it: "env/r4.6_py3.13-release GDAL/3.10.0".
pub fn split_modules(list: &str) -> (String, Vec<String>) {
    let mut w = list.split_whitespace();
    let first = w.next().unwrap_or("").to_owned();
    if first.starts_with("env/") || first.is_empty() {
        (first, w.map(str::to_owned).collect())
    } else {
        // An older pick with no env first: everything layers, no base yet.
        (String::new(), list.split_whitespace().map(str::to_owned).collect())
    }
}

pub fn join_modules(base: &str, extra: &[String]) -> String {
    std::iter::once(base).chain(extra.iter().map(String::as_str)).filter(|m| !m.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Modules layered on the env, any of the stack's (Lmod loads them after it,
/// in the order picked): a filter and a tick per module.
pub fn extra_menu(ui: &mut egui::Ui, current: &mut String, modules: &Option<Modules>, filter: &mut String) {
    let (base, mut extra) = split_modules(current);
    let label = if extra.is_empty() { "+ modules".to_owned() } else { format!("+ {}", extra.len()) };
    let tip = if extra.is_empty() { "layer other modules on the environment (GDAL, CmdStan, Apptainer …)".to_owned() } else { format!("layered on the environment: {}", extra.join(" ")) };
    let mut changed = false;
    ui.menu_button(RichText::new(label).size(12.0).color(theme::muted()), |ui| {
        ui.set_max_height(420.0);
        ui.add(egui::TextEdit::singleline(filter).hint_text("filter modules").desired_width(260.0));
        if !extra.is_empty() && ui.button("clear all").clicked() {
            extra.clear();
            changed = true;
        }
        ui.separator();
        let Some(m) = modules else {
            ui.add(crate::ui::kit::spinner::Spinner::new());
            return;
        };
        let f = filter.to_ascii_lowercase();
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for name in m.other.iter().chain(&m.r).chain(&m.python).filter(|n| f.is_empty() || n.to_ascii_lowercase().contains(&f)).take(400) {
                let mut on = extra.contains(name);
                if ui.checkbox(&mut on, RichText::new(name).monospace().size(12.0)).changed() {
                    if on {
                        extra.push(name.clone());
                    } else {
                        extra.retain(|x| x != name);
                    }
                    changed = true;
                }
            }
        });
    })
    .response
    .on_hover_text(tip);
    if changed {
        *current = join_modules(&base, &extra);
    }
}
