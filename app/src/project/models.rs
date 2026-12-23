//! The models the agent's picker offers, named and ordered from the ids the
//! providers list (host/offered.rs). A typed list went stale the day a model
//! came out: from 2026-12-21 the menu said "Opus 5.5" while `opus` ran 5.6,
//! and 5.5 could not be picked (operator, 2026-12-23: "need to be able to use
//! 5.5 and 5.6 models cove and whichever are currently available").
//!
//! A pick is a string the runner takes: `opus` (Anthropic's name for its
//! newest Opus) or an exact `claude-opus-5-5`, on the API, or with `sub-` in
//! front on a subscription; `gpt-…`; `bedrock:<inference profile>`.

use crate::api::OfferedModels;

/// Where a thread starts when nothing else was chosen: the newest Opus, on
/// the person's own Claude.
pub const FIRST: &str = "sub-opus";

/// What is offered where a provider's list cannot be read: a desktop with no
/// key and not signed in, a company's own server. Read from each on 2026-12-23.
const CLAUDE: [&str; 13] = [
    "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-6", "claude-sonnet-5-5", "claude-sonnet-5",
    "claude-fable-5-2", "claude-fable-5-1", "claude-fable-5", "claude-haiku-5-5", "claude-haiku-4-5-20251001", "claude-opus-4-8", "claude-sonnet-4-6",
];
const OPENAI: [&str; 4] = ["gpt-6.3-astra", "gpt-5.5", "gpt-5.4-mini", "gpt-5.3-codex"];
const BEDROCK: [&str; 7] = [
    "global.anthropic.claude-opus-5-6", "global.anthropic.claude-opus-5-5", "global.anthropic.claude-sonnet-5-6", "global.anthropic.claude-sonnet-5-5",
    "global.anthropic.claude-fable-5-2", "global.anthropic.claude-haiku-5-5", "us.amazon.ergo-1.0",
];

/// Largest first, the order they are listed in.
const FAMILIES: [&str; 4] = ["opus", "sonnet", "fable", "haiku"];

/// One Claude model: its place in FAMILIES, and its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claude {
    family: usize,
    version: (u32, u32),
}

/// `claude-opus-5-5`, `claude-haiku-4-5-20251001`, `claude-opus-4-6-v1`,
/// `claude-sonnet-4-5-20250929-v1:0`: the family, then one or two short
/// numbers; a date or revision after them is not the version.
fn claude(id: &str) -> Option<Claude> {
    let mut parts = id.strip_prefix("claude-")?.split('-');
    let family = parts.next()?;
    let family = FAMILIES.iter().position(|f| *f == family)?;
    let mut n = parts.map_while(|p| (p.len() <= 2).then(|| p.parse::<u32>().ok()).flatten());
    Some(Claude { family, version: (n.next()?, n.next().unwrap_or(0)) })
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
}

impl Claude {
    fn name(self) -> String {
        let v = match self.version {
            (a, 0) => a.to_string(),
            (a, b) => format!("{a}.{b}"),
        };
        format!("{} {v}", capital(FAMILIES[self.family]))
    }
}

/// The Claude ids, newest first within each family.
fn sorted<'a>(ids: impl IntoIterator<Item = &'a String>) -> Vec<(Claude, &'a String)> {
    let mut v: Vec<_> = ids.into_iter().filter_map(|id| Some((claude(id)?, id))).collect();
    v.sort_by_key(|(c, _)| (c.family, std::cmp::Reverse(c.version)));
    v.dedup_by_key(|(c, _)| *c);
    v
}

fn gpt_name(id: &str) -> String {
    let mut parts = id.trim_start_matches("gpt-").split('-');
    let v = parts.next().unwrap_or_default();
    let rest: String = parts.map(|p| format!(" {}", if p == "mini" || p == "nano" { p.to_owned() } else { capital(p) })).collect();
    format!("GPT-{v}{rest}")
}

/// `global.anthropic.claude-opus-5-6` and `us.amazon.ergo-1.0`, as a person
/// names them; a profile of something else is not offered.
fn bedrock_name(id: &str) -> Option<String> {
    let (_, model) = id.split_once('.')?;
    match model.split_once('.')? {
        ("anthropic", m) => claude(m).map(Claude::name),
        ("amazon", m) if m.starts_with("ergo-") => Some(format!("Ergo {} (Amazon)", m.trim_start_matches("ergo-"))),
        _ => None,
    }
}

/// A row of the picker: what the runner is given, and its name.
pub type Row = (String, String);

/// Each provider's list as read, or the built-in one where it is empty.
pub fn or_built_in(mut o: OfferedModels) -> OfferedModels {
    let fill = |v: &mut Vec<String>, d: &[&str]| {
        if v.is_empty() {
            *v = d.iter().map(|s| (*s).to_owned()).collect();
        }
    };
    if sorted(&o.anthropic).is_empty() {
        o.anthropic.clear();
    }
    fill(&mut o.anthropic, &CLAUDE);
    fill(&mut o.openai, &OPENAI);
    fill(&mut o.bedrock, &BEDROCK);
    o
}

/// The Claude rows for one way of paying (`sub-` or nothing). First each
/// family's newest under Anthropic's own short name, which moves to the next
/// one when it comes out; then exact versions of the newest generation, which
/// stay where they are; then the variants. The generation before is `older`.
fn claude_rows(ids: &[String], pay: &str) -> (Vec<Row>, Vec<Row>) {
    let all = sorted(ids);
    let newest = |f: usize| all.iter().find(|(c, _)| c.family == f).map(|(c, _)| *c);
    let generation = all.iter().map(|(c, _)| c.version.0).max().unwrap_or(0);
    let (mut rows, mut older) = (Vec::new(), Vec::new());
    for c in (0..FAMILIES.len()).filter_map(newest) {
        rows.push((format!("{pay}{}", FAMILIES[c.family]), format!("{} · newest {}", c.name(), capital(FAMILIES[c.family]))));
    }
    for (c, id) in &all {
        let row = (format!("{pay}{id}"), c.name());
        if c.version.0 == generation { rows.push(row) } else { older.push(row) }
    }
    // Haiku has no 1M alias in the CLI.
    for c in (0..3).filter_map(newest) {
        rows.push((format!("{pay}{}[1m]", FAMILIES[c.family]), format!("{}, 1M context", c.name())));
    }
    rows.push((format!("{pay}opusplan"), "Opus plans, Sonnet builds".into()));
    (rows, older)
}

/// The whole menu: a heading and its rows, in order.
pub fn menu(o: &OfferedModels) -> Vec<(&'static str, Vec<Row>)> {
    let ((sub, sub_older), (api, api_older)) = (claude_rows(&o.anthropic, "sub-"), claude_rows(&o.anthropic, ""));
    let openai = o.openai.iter().map(|id| (id.clone(), gpt_name(id))).collect();
    let mut bedrock: Vec<Row> = Vec::new();
    // One row a model: the global profile, which any region can call, before
    // a region's own.
    let mut ids: Vec<&String> = o.bedrock.iter().collect();
    ids.sort_by_key(|id| {
        let c = id.splitn(3, '.').nth(2).and_then(claude);
        (c.is_none(), c.map(|c| (c.family, std::cmp::Reverse(c.version))), !id.starts_with("global."))
    });
    for id in ids {
        if let Some(n) = bedrock_name(id).filter(|n| !bedrock.iter().any(|(_, have)| have == n)) {
            bedrock.push((format!("bedrock:{id}"), n));
        }
    }
    [
        ("Anthropic · subscription", sub),
        ("Anthropic · API", api),
        ("OpenAI · API", openai),
        ("Amazon Bedrock · your AWS", bedrock),
        ("Older Claude · subscription", sub_older),
        ("Older Claude · API", api_older),
    ]
    .into_iter()
    .filter(|(_, r)| !r.is_empty())
    .collect()
}

/// A pick this menu could have made, whether or not today's lists hold it: a
/// thread keeps its model while the lists are still being read.
pub fn known(model: &str) -> bool {
    label(model, &OfferedModels::default()).is_some()
}

/// "Opus 5.6 · subscription": the pick on the bar.
pub fn label(model: &str, o: &OfferedModels) -> Option<String> {
    if let Some(id) = model.strip_prefix("bedrock:") {
        return bedrock_name(id).map(|n| format!("{n} · your Bedrock"));
    }
    if model.starts_with("gpt-") {
        return Some(format!("{} · OpenAI", gpt_name(model)));
    }
    let (id, pay) = model.strip_prefix("sub-").map_or((model, "API"), |m| (m, "subscription"));
    let (id, long) = id.strip_suffix("[1m]").map_or((id, ""), |m| (m, ", 1M context"));
    let name = if id == "opusplan" {
        "Opus plans, Sonnet builds".to_owned()
    } else if let Some(f) = FAMILIES.iter().position(|f| *f == id) {
        sorted(&o.anthropic).iter().find(|(c, _)| c.family == f).map_or_else(|| capital(id), |(c, _)| c.name())
    } else {
        claude(id)?.name()
    };
    Some(format!("{name}{long} · {pay}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(o: &OfferedModels, head: &str) -> Vec<Row> {
        menu(o).into_iter().find(|(h, _)| *h == head).map(|(_, r)| r).unwrap_or_default()
    }

    #[test]
    fn a_version_is_read_from_every_kind_of_id() {
        for (id, name) in [
            ("claude-opus-5-6", "Opus 5.6"),
            ("claude-opus-5", "Opus 5"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("claude-opus-4-6-v1", "Opus 4.6"),
            ("claude-sonnet-4-5-20250929-v1:0", "Sonnet 4.5"),
        ] {
            assert_eq!(claude(id).unwrap().name(), name);
        }
        assert!(claude("claude-next").is_none() && claude("gpt-5.5").is_none());
    }

    #[test]
    fn both_the_newest_and_the_one_before_can_be_picked() {
        let o = or_built_in(OfferedModels::default());
        let r = rows(&o, "Anthropic · subscription");
        assert_eq!(r[0], (FIRST.into(), "Opus 5.6 · newest Opus".into()));
        for id in ["sub-claude-opus-5-6", "sub-claude-opus-5-5", "sub-claude-sonnet-5-6", "sub-claude-sonnet-5-5", "sub-opus[1m]"] {
            assert!(r.iter().any(|(m, _)| m == id), "{id}");
        }
        assert!(rows(&o, "Older Claude · API").iter().any(|(m, _)| m == "claude-opus-4-8"));
        let b = rows(&o, "Amazon Bedrock · your AWS");
        assert_eq!(b[0], ("bedrock:global.anthropic.claude-opus-5-6".into(), "Opus 5.6".into()));
    }

    #[test]
    fn a_model_that_comes_out_is_offered_with_no_change_here() {
        let o = or_built_in(OfferedModels { anthropic: vec!["claude-opus-6".into(), "claude-opus-5-6".into()], ..Default::default() });
        assert_eq!(rows(&o, "Anthropic · API")[0], ("opus".into(), "Opus 6 · newest Opus".into()));
        assert_eq!(label("sub-opus", &o).unwrap(), "Opus 6 · subscription");
        assert_eq!(label("sub-claude-opus-5-6", &o).unwrap(), "Opus 5.6 · subscription", "an exact pick stays");
    }

    #[test]
    fn one_bedrock_row_a_model_the_global_one_first() {
        let ids = ["us.anthropic.claude-opus-5-6", "global.anthropic.claude-opus-5-6", "us.anthropic.claude-opus-4-5-20251101-v1:0", "us.meta.llama4"];
        let o = OfferedModels { bedrock: ids.map(str::to_owned).to_vec(), ..Default::default() };
        let r = rows(&o, "Amazon Bedrock · your AWS");
        assert_eq!(r.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), ["bedrock:global.anthropic.claude-opus-5-6", "bedrock:us.anthropic.claude-opus-4-5-20251101-v1:0"]);
    }

    #[test]
    fn every_pick_kept_from_before_still_has_a_name() {
        for m in ["sub-opus", "sonnet", "fable[1m]", "sub-opusplan", "haiku", "gpt-5.4-mini", "bedrock:global.anthropic.claude-fable-5-2", "bedrock:us.amazon.ergo-1.0"] {
            assert!(known(m), "{m}");
        }
        assert!(!known("") && !known("sub-") && !known("something"));
        assert_eq!(label("gpt-6.3-astra", &OfferedModels::default()).unwrap(), "GPT-6.3 Astra · OpenAI");
    }
}
