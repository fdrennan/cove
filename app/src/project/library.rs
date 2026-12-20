//! A person's projects as a library, not a folder list (operator, 2026-12-01:
//! "frameworks are only one dimension of a project. Users should be equally
//! comfortable navigating Cove by technology, purpose, activity, relationships
//! or personal interests"). What the person says about each project - how
//! alive it is, the collections it belongs to, what it was made from - and how
//! they like Projects shown, grouped and sorted. Kept with the tabs and
//! favorites (ui/ide/tabs.rs), so it is theirs wherever Cove keeps those.
//!
//! The facts Cove reads (name, framework, language, owner, when it changed)
//! come from `DomainInfo`; this holds only what the person decides.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::api::DomainInfo;

/// How alive a project is. Active is the default and is never written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Active,
    Experiment,
    Paused,
    Archived,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Active, Status::Experiment, Status::Paused, Status::Archived];

    pub fn word(self) -> &'static str {
        match self {
            Status::Active => "Active",
            Status::Experiment => "Experiment",
            Status::Paused => "Paused",
            Status::Archived => "Archived",
        }
    }

    /// A shape for it, read without colour (the operator is colour blind).
    pub fn mark(self) -> &'static str {
        match self {
            Status::Active => "●",
            Status::Experiment => "◇",
            Status::Paused => "‖",
            Status::Archived => "▢",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default, skip_serializing_if = "is_active")]
    pub status: Status,
    /// The person's own collections; a project can be in several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<String>,
    /// The project it was made from (a duplicate, or a fork of a template
    /// project): its genealogy.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
}

fn is_active(s: &Status) -> bool {
    *s == Status::Active
}

impl Meta {
    fn is_empty(&self) -> bool {
        self.status == Status::Active && self.collections.is_empty() && self.from.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    List,
    Gallery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    /// Favorites, recent, then everything: Projects as it always opened.
    #[default]
    None,
    Collection,
    Status,
    Framework,
    Language,
    /// This week, this month, earlier: when it last changed.
    Activity,
    Owner,
}

impl GroupBy {
    pub const ALL: [GroupBy; 7] = [GroupBy::None, GroupBy::Collection, GroupBy::Status, GroupBy::Framework, GroupBy::Language, GroupBy::Activity, GroupBy::Owner];

    pub fn word(self) -> &'static str {
        match self {
            GroupBy::None => "No groups",
            GroupBy::Collection => "Collection",
            GroupBy::Status => "Status",
            GroupBy::Framework => "Framework",
            GroupBy::Language => "Language",
            GroupBy::Activity => "When it changed",
            GroupBy::Owner => "Owner",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Opened here most recently, then changed most recently.
    #[default]
    Recent,
    Changed,
    Name,
    Created,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Recent, Sort::Changed, Sort::Name, Sort::Created];

    pub fn word(self) -> &'static str {
        match self {
            Sort::Recent => "Recently opened",
            Sort::Changed => "Recently changed",
            Sort::Name => "Name",
            Sort::Created => "Newest",
        }
    }
}

/// Everything the person decides about their projects and how they look.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub meta: BTreeMap<String, Meta>,
    #[serde(default)]
    pub view: View,
    #[serde(default)]
    pub group: GroupBy,
    #[serde(default)]
    pub sort: Sort,
    /// Archived projects shown too (they are hidden until asked for).
    #[serde(default)]
    pub show_archived: bool,
    /// The collection or status picked as a filter ("" = all).
    #[serde(default)]
    pub only: String,
}

impl Library {
    pub fn meta(&self, host: &str) -> Meta {
        self.meta.get(host).cloned().unwrap_or_default()
    }

    fn edit(&mut self, host: &str, f: impl FnOnce(&mut Meta)) {
        let m = self.meta.entry(host.to_owned()).or_default();
        f(m);
        if m.is_empty() {
            self.meta.remove(host);
        }
    }

    pub fn set_status(&mut self, host: &str, s: Status) {
        self.edit(host, |m| m.status = s);
    }

    /// In `name` or out of it, by turns. A collection is its name: trimmed,
    /// and the same however it is capitalised.
    pub fn toggle_collection(&mut self, host: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.edit(host, |m| match m.collections.iter().position(|c| c.eq_ignore_ascii_case(name)) {
            Some(i) => {
                m.collections.remove(i);
            }
            None => m.collections.push(name.to_owned()),
        });
    }

    #[cfg(test)]
    pub fn set_from(&mut self, host: &str, from: &str) {
        self.edit(host, |m| m.from = from.to_owned());
    }

    /// Every collection in use, by name.
    pub fn collections(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in self.meta.values().flat_map(|m| m.collections.iter()) {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
                out.push(c.clone());
            }
        }
        out.sort_by_key(|c| c.to_lowercase());
        out
    }

    /// Projects gone from the list take what was said about them along.
    pub fn follow(&mut self, listed: &[String]) {
        self.meta.retain(|h, _| listed.contains(h));
    }

    #[cfg(test)]
    /// Projects made from `host`, and what `host` was made from.
    pub fn family(&self, host: &str) -> (Option<String>, Vec<String>) {
        let parent = self.meta.get(host).map(|m| m.from.clone()).filter(|f| !f.is_empty());
        let children = self.meta.iter().filter(|(_, m)| m.from == host).map(|(h, _)| h.clone()).collect();
        (parent, children)
    }

    /// The person organised Projects (a group, a sort, a filter or the
    /// gallery): it lists by those instead of favorites, recent, everything.
    pub fn organised(&self) -> bool {
        self.group != GroupBy::None || self.sort != Sort::Recent || !self.only.is_empty() || self.view != View::List || self.show_archived
    }

    /// Shown under the current filter: archived ones only when asked, and the
    /// picked collection or status.
    pub fn shows(&self, host: &str) -> bool {
        let m = self.meta(host);
        if m.status == Status::Archived && !self.show_archived && self.only != Status::Archived.word() {
            return false;
        }
        match self.only.as_str() {
            "" => true,
            o if Status::ALL.iter().any(|s| s.word() == o) => m.status.word() == o,
            o => m.collections.iter().any(|c| c.eq_ignore_ascii_case(o)),
        }
    }
}

/// How well `d` answers `q`: every word of the query must be found in its
/// name, title, site name, framework, language, owner, status or
/// collections; a name that starts with the query ranks first. None = no
/// match.
pub fn score(q: &str, d: &DomainInfo, m: &Meta) -> Option<u32> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let host = d.host.to_lowercase();
    let hay = format!("{host} {} {} {} {} {} {} {}", d.title, d.site_name, d.framework, d.language, d.owner, m.status.word(), m.collections.join(" ")).to_lowercase();
    if !q.split_whitespace().all(|w| hay.contains(w)) {
        return None;
    }
    Some(if host == q {
        3
    } else if host.starts_with(&q) {
        2
    } else if host.contains(&q) {
        1
    } else {
        0
    })
}

/// Seconds in a week and a month, for Activity.
const WEEK: u64 = 7 * 86_400;
const MONTH: u64 = 30 * 86_400;

/// The groups `ds` fall into under `by`, each with its projects in order. A
/// project in two collections is in both groups; one in none is under "No
/// collection".
pub fn groups<'a>(by: GroupBy, ds: &[&'a DomainInfo], lib: &Library, now: u64) -> Vec<(String, Vec<&'a DomainInfo>)> {
    let mut out: Vec<(String, Vec<&'a DomainInfo>)> = Vec::new();
    let mut put = |k: String, d: &'a DomainInfo| match out.iter_mut().find(|(g, _)| *g == k) {
        Some((_, v)) => v.push(d),
        None => out.push((k, vec![d])),
    };
    for d in ds {
        let m = lib.meta(&d.host);
        match by {
            GroupBy::None => put(String::new(), d),
            GroupBy::Collection if m.collections.is_empty() => put("No collection".into(), d),
            GroupBy::Collection => {
                for c in &m.collections {
                    put(c.clone(), d);
                }
            }
            GroupBy::Status => put(m.status.word().into(), d),
            GroupBy::Framework => put(if d.framework.is_empty() { "Not known".into() } else { d.framework.clone() }, d),
            GroupBy::Language => put(if d.language.is_empty() { "Not known".into() } else { d.language.clone() }, d),
            GroupBy::Owner => put(if d.owner.is_empty() { "Yours".into() } else { d.owner.clone() }, d),
            GroupBy::Activity => {
                let age = now.saturating_sub(d.modified);
                put(
                    if d.modified == 0 {
                        "Not known".into()
                    } else if age < WEEK {
                        "This week".into()
                    } else if age < MONTH {
                        "This month".into()
                    } else {
                        "Earlier".into()
                    },
                    d,
                )
            }
        }
    }
    // Statuses and activity in their own order; the rest by name, with the
    // catch-all group last.
    let rank = |k: &str| -> (u8, String) {
        if let Some(i) = Status::ALL.iter().position(|s| s.word() == k) {
            return (0, format!("{i}"));
        }
        if let Some(i) = ["This week", "This month", "Earlier"].iter().position(|w| *w == k) {
            return (0, format!("{i}"));
        }
        (if matches!(k, "No collection" | "Not known") { 2 } else { 1 }, k.to_lowercase())
    };
    out.sort_by_key(|(k, _)| rank(k));
    out
}

/// Projects worth a second look (project rediscovery): not opened here in a
/// long while, but worked on for real - changed well after they were made.
pub fn forgotten<'a>(ds: &[&'a DomainInfo], opened: &[String], lib: &Library, now: u64) -> Vec<&'a DomainInfo> {
    let mut out: Vec<&DomainInfo> = ds
        .iter()
        .copied()
        .filter(|d| !opened.iter().take(20).any(|h| *h == d.host))
        .filter(|d| lib.meta(&d.host).status != Status::Archived)
        .filter(|d| d.modified > 0 && now.saturating_sub(d.modified) > MONTH && d.created > 0 && d.modified > d.created + WEEK)
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(host: &str, framework: &str, modified: u64) -> DomainInfo {
        DomainInfo { host: host.into(), framework: framework.into(), language: "r".into(), modified, ..Default::default() }
    }

    #[test]
    fn a_project_lives_in_several_collections_and_takes_them_along() {
        let mut lib = Library::default();
        lib.toggle_collection("a.io", "Client work");
        lib.toggle_collection("a.io", "Maps");
        lib.toggle_collection("b.io", "client work");
        assert_eq!(lib.collections(), vec!["Client work", "Maps"]);
        lib.toggle_collection("a.io", "MAPS");
        assert_eq!(lib.meta("a.io").collections, vec!["Client work"]);
        lib.set_status("a.io", Status::Experiment);
        lib.follow(&["b.io".into()]);
        assert!(lib.meta.get("a.io").is_none());
        lib.toggle_collection("b.io", "client work");
        assert!(lib.meta.is_empty(), "nothing said, nothing kept");
    }

    #[test]
    fn search_reaches_every_dimension() {
        let mut lib = Library::default();
        lib.toggle_collection("quakes.io", "Earth science");
        lib.set_status("quakes.io", Status::Experiment);
        let q = DomainInfo { host: "quakes.io".into(), title: "Seismic map".into(), framework: "genie".into(), language: "julia".into(), ..Default::default() };
        let m = lib.meta("quakes.io");
        for hit in ["quakes", "seismic", "genie", "julia", "earth", "experiment", "julia map"] {
            assert!(score(hit, &q, &m).is_some(), "{hit}");
        }
        assert!(score("python", &q, &m).is_none());
        assert!(score("quakes", &q, &m) > score("seismic", &q, &m), "a name match ranks first");
    }

    #[test]
    fn groups_by_collection_status_and_activity() {
        let now = 100 * 86_400;
        let (a, b, c) = (d("a.io", "shiny", now - 86_400), d("b.io", "react", now - 10 * 86_400), d("c.io", "", now - 90 * 86_400));
        let mut lib = Library::default();
        lib.toggle_collection("a.io", "Maps");
        lib.toggle_collection("a.io", "Work");
        lib.toggle_collection("b.io", "Work");
        lib.set_status("c.io", Status::Paused);
        let ds = [&a, &b, &c];
        let by = |g| groups(g, &ds, &lib, now).into_iter().map(|(k, v)| (k, v.iter().map(|d| d.host.as_str()).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(by(GroupBy::Collection), vec![("Maps".into(), vec!["a.io"]), ("Work".into(), vec!["a.io", "b.io"]), ("No collection".into(), vec!["c.io"])]);
        assert_eq!(by(GroupBy::Status), vec![("Active".into(), vec!["a.io", "b.io"]), ("Paused".into(), vec!["c.io"])]);
        assert_eq!(by(GroupBy::Activity), vec![("This week".into(), vec!["a.io"]), ("This month".into(), vec!["b.io"]), ("Earlier".into(), vec!["c.io"])]);
        assert_eq!(by(GroupBy::Framework).last().unwrap().0, "Not known");
    }

    #[test]
    fn archived_hide_until_asked_and_filters_pick() {
        let mut lib = Library::default();
        lib.set_status("old.io", Status::Archived);
        lib.toggle_collection("new.io", "Maps");
        assert!(!lib.shows("old.io") && lib.shows("new.io"));
        lib.only = "Archived".into();
        assert!(lib.shows("old.io") && !lib.shows("new.io"));
        lib.only = "maps".into();
        assert!(lib.shows("new.io") && !lib.shows("other.io"));
    }

    #[test]
    fn family_and_forgotten_work() {
        let mut lib = Library::default();
        lib.set_from("copy.io", "orig.io");
        assert_eq!(lib.family("copy.io"), (Some("orig.io".into()), vec![]));
        assert_eq!(lib.family("orig.io"), (None, vec!["copy.io".into()]));
        let now = 400 * 86_400;
        let worked = DomainInfo { host: "worked.io".into(), created: 10 * 86_400, modified: 200 * 86_400, ..Default::default() };
        let untouched = DomainInfo { host: "untouched.io".into(), created: 10 * 86_400, modified: 10 * 86_400 + 60, ..Default::default() };
        let recent = DomainInfo { host: "recent.io".into(), created: 10 * 86_400, modified: 200 * 86_400, ..Default::default() };
        let got: Vec<&str> = forgotten(&[&worked, &untouched, &recent], &["recent.io".into()], &lib, now).iter().map(|d| d.host.as_str()).collect();
        assert_eq!(got, vec!["worked.io"]);
    }

    #[test]
    fn an_old_saved_library_reads() {
        let lib: Library = serde_json::from_str("{}").unwrap();
        assert_eq!(lib, Library::default());
        let s = serde_json::to_string(&Library { meta: [("a.io".to_owned(), Meta { collections: vec!["Maps".into()], ..Default::default() })].into(), ..Default::default() }).unwrap();
        assert!(!s.contains("status"), "Active is never written: {s}");
    }
}
