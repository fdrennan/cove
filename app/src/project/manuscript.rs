//! A document read as a manuscript: its labels, its cross-references, and
//! what is wrong with them, plus the page the Side by side view draws.
//!
//! The idea is Enscribe's (enscribejs, 2026-12-16 on r/rstats): the source
//! beside the page it makes, with no compile step, and one plain line for
//! everything that will not come out right. None of its code is here. Quarto
//! tells you `?@fig-x` only after a full render, in the output; this says it
//! as you type, at the line.
//!
//! Plain text in, plain data out: no drawing and no files (project/mod.rs).

use std::collections::HashMap;
use std::sync::LazyLock;

use regex_lite::Regex;

/// Quarto's cross-reference kinds: the label prefix and the word a reader sees.
pub const KINDS: [(&str, &str); 13] = [
    ("fig", "Figure"),
    ("tbl", "Table"),
    ("eq", "Equation"),
    ("sec", "Section"),
    ("thm", "Theorem"),
    ("lem", "Lemma"),
    ("cor", "Corollary"),
    ("prp", "Proposition"),
    ("cnj", "Conjecture"),
    ("def", "Definition"),
    ("exm", "Example"),
    ("exr", "Exercise"),
    ("lst", "Listing"),
];

fn word(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("Item", |(_, w)| w)
}

/// A file Side by side can draw.
pub fn manuscript(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_ascii_lowercase().as_str(), "qmd" | "rmd" | "md" | "markdown"))
}

/// One labelled thing: `fig-growth` on line 12, the 2nd figure.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub id: String,
    pub line: usize,
    pub number: usize,
    /// A section's heading, which is what its reference reads as.
    pub title: String,
}

/// Something that will not come out right, at its line (1-based).
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub line: usize,
    pub text: String,
}

const IDS: &str = r"(?:fig|tbl|eq|sec|thm|lem|cor|prp|cnj|def|exm|exr|lst)-[A-Za-z0-9_:-]*[A-Za-z0-9_]";

static DEF: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\{{#({IDS})")).unwrap());
static REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?:^|[^A-Za-z0-9_.@/])@({IDS})")).unwrap());
static OPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*(?:#|//)\|\s*([A-Za-z0-9_-]+)\s*:\s*["']?(.*?)["']?\s*$"#).unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`]*`").unwrap());
static ATTRS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\{[#.][^}]*\}\s*$").unwrap());
static WHOLE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("^{IDS}$")).unwrap());
static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*!\[([^\]]*)\]\(([^)\s]*)[^)]*\)\s*(\{[^}]*\})?\s*$").unwrap());

/// One line of the document, as the scan sees it.
#[derive(Clone, Copy, PartialEq)]
enum Where {
    Yaml,
    Prose,
    /// Inside a fenced block; true when it runs (`{r}`, `{python}`).
    Fence(bool),
}

struct Line<'a> {
    text: &'a str,
    at: Where,
    /// A fence's opening or closing line.
    edge: bool,
}

fn fence(t: &str) -> Option<(char, usize)> {
    let s = t.trim_start();
    let c = s.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = s.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut open: Option<(char, usize, bool)> = None;
    let mut yaml = text.starts_with("---\n") || text.starts_with("---\r\n");
    for (i, t) in text.lines().enumerate() {
        if yaml {
            let end = i > 0 && matches!(t.trim_end(), "---" | "...");
            out.push(Line { text: t, at: Where::Yaml, edge: i == 0 || end });
            yaml = !end;
            continue;
        }
        match (open, fence(t)) {
            (Some((c, n, runs)), Some((c2, n2))) if c == c2 && n2 >= n && t.trim().chars().all(|x| x == c) => {
                out.push(Line { text: t, at: Where::Fence(runs), edge: true });
                open = None;
            }
            (Some((_, _, runs)), _) => out.push(Line { text: t, at: Where::Fence(runs), edge: false }),
            (None, Some((c, n))) => {
                let info = t.trim_start().trim_start_matches(c).trim();
                let runs = info.starts_with('{') && !info.starts_with("{=") && !info.starts_with("{.");
                open = Some((c, n, runs));
                out.push(Line { text: t, at: Where::Fence(runs), edge: true });
            }
            (None, None) => out.push(Line { text: t, at: Where::Prose, edge: false }),
        }
    }
    out
}

/// Every label, in the order a reader meets it, numbered within its kind.
pub fn labels(text: &str) -> Vec<Label> {
    let mut out: Vec<Label> = Vec::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut push = |id: &str, line: usize, title: String, out: &mut Vec<Label>| {
        let kind = id.split('-').next().unwrap_or("").to_owned();
        let n = count.entry(kind).or_default();
        *n += 1;
        out.push(Label { id: id.to_owned(), line, number: *n, title });
    };
    for (i, l) in lines(text).iter().enumerate() {
        match l.at {
            Where::Prose => {
                for c in DEF.captures_iter(l.text) {
                    let title = if l.text.trim_start().starts_with('#') { ATTRS.replace(l.text.trim_start().trim_start_matches('#').trim(), "").into_owned() } else { String::new() };
                    push(&c[1], i + 1, title, &mut out);
                }
            }
            Where::Fence(true) if !l.edge => {
                if let Some(c) = OPT.captures(l.text).filter(|c| &c[1] == "label") {
                    let id = c[2].trim().to_owned();
                    if WHOLE_ID.is_match(&id) {
                        push(&id, i + 1, String::new(), &mut out);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Every `@fig-x` in the prose, with its line. Inline code is not prose.
fn refs(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (i, l) in lines(text).iter().enumerate().filter(|(_, l)| l.at == Where::Prose) {
        let plain = CODE.replace_all(l.text, |m: &regex_lite::Captures| " ".repeat(m[0].len()));
        for c in REF.captures_iter(&plain) {
            out.push((c[1].to_owned(), i + 1));
        }
    }
    out
}

/// What will not come out right: a reference to nothing, a label used
/// twice, a figure or table chunk Quarto will not number.
pub fn problems(text: &str) -> Vec<Problem> {
    let labels = labels(text);
    let mut out = Vec::new();
    let mut first: HashMap<&str, usize> = HashMap::new();
    for l in &labels {
        match first.get(l.id.as_str()) {
            Some(at) => out.push(Problem { line: l.line, text: format!("{} is labelled twice (first on line {at}): references go to the first", l.id) }),
            None => {
                first.insert(&l.id, l.line);
            }
        }
    }
    for (id, line) in refs(text) {
        if !first.contains_key(id.as_str()) {
            let kind = id.split('-').next().unwrap_or("");
            out.push(Problem { line, text: format!("@{id} points at nothing: no {} is labelled {id}, so the page shows ?@{id}", word(kind).to_lowercase()) });
        }
    }
    // A chunk labelled fig-/tbl- needs its caption to be numbered.
    let all = lines(text);
    let mut chunk: Vec<(String, String, usize)> = Vec::new();
    for (i, l) in all.iter().enumerate() {
        if let Where::Fence(true) = l.at {
            if l.edge {
                if let Some((_, id, line)) = chunk.iter().find(|(k, _, _)| k == "label") {
                    let kind = id.split('-').next().unwrap_or("");
                    if matches!(kind, "fig" | "tbl") && !chunk.iter().any(|(k, _, _)| k == &format!("{kind}-cap")) {
                        out.push(Problem { line: *line, text: format!("{id} has no {kind}-cap, so Quarto will not number it and @{id} will not resolve") });
                    }
                }
                chunk.clear();
            } else if let Some(c) = OPT.captures(l.text) {
                chunk.push((c[1].to_owned(), c[2].trim().to_owned(), i + 1));
            }
        }
    }
    out.sort_by_key(|p| p.line);
    out
}

/// What a reference reads as on the page: "Figure 2", or Quarto's `?@x`.
fn reads(id: &str, by: &HashMap<String, Label>) -> String {
    let kind = id.split('-').next().unwrap_or("");
    match by.get(id) {
        Some(l) if kind == "sec" && !l.title.is_empty() => format!("Section “{}”", l.title),
        Some(l) => format!("{} {}", word(kind), l.number),
        None => format!("**?@{id}**"),
    }
}

fn swap_refs(t: &str, by: &HashMap<String, Label>) -> String {
    // Inline code keeps its @s.
    let mut out = String::new();
    let mut last = 0;
    for m in CODE.find_iter(t) {
        out.push_str(&REF.replace_all(&t[last..m.start()], |c: &regex_lite::Captures| {
            let lead = &c[0][..c[0].len() - c[1].len() - 1];
            format!("{lead}{}", reads(&c[1], by))
        }));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&REF.replace_all(&t[last..], |c: &regex_lite::Captures| {
        let lead = &c[0][..c[0].len() - c[1].len() - 1];
        format!("{lead}{}", reads(&c[1], by))
    }));
    out
}

/// The page Side by side draws, as the markdown `ui/kit/md.rs` reads: the
/// title from the front matter, references numbered, chunk options and
/// attributes out of sight, callouts as quotes, figures with their numbers.
pub fn page(text: &str) -> String {
    let labels = labels(text);
    let by: HashMap<String, Label> = labels.iter().rev().map(|l| (l.id.clone(), l.clone())).collect();
    let mut out: Vec<String> = Vec::new();
    let mut yaml: Vec<&str> = Vec::new();
    // Open divs: Some(quote prefix) for a callout or theorem, None otherwise.
    let mut divs: Vec<bool> = Vec::new();
    let mut chunk_opts: Vec<(String, String)> = Vec::new();
    let all = lines(text);
    for l in &all {
        let quoted = divs.iter().filter(|q| **q).count();
        let lead = "> ".repeat(quoted);
        match l.at {
            Where::Yaml => {
                if !l.edge {
                    yaml.push(l.text);
                } else if !yaml.is_empty() || out.is_empty() && l.text.trim() != "---" {
                    // The closing ---: the title block.
                    let get = |k: &str| yaml.iter().find_map(|y| y.strip_prefix(k).and_then(|r| r.strip_prefix(':'))).map(|v| v.trim().trim_matches(['"', '\'']).to_owned()).filter(|v| !v.is_empty());
                    if let Some(t) = get("title") {
                        out.push(format!("# {t}"));
                    }
                    if let Some(s) = get("subtitle") {
                        out.push(format!("*{s}*"));
                    }
                    if let Some(a) = get("author") {
                        out.push(String::new());
                        out.push(a);
                    }
                    out.push(String::new());
                }
            }
            Where::Fence(runs) => {
                if runs && !l.edge {
                    if let Some(c) = OPT.captures(l.text) {
                        chunk_opts.push((c[1].to_owned(), c[2].trim().to_owned()));
                        continue;
                    }
                }
                if l.edge && runs {
                    let t = l.text.trim_start();
                    let c = t.chars().next().unwrap_or('`');
                    let info = t.trim_start_matches(c).trim();
                    if !info.is_empty() {
                        // The opening line: ```{r label, echo=FALSE} → ```r
                        let lang = info.trim_matches(['{', '}']).split([' ', ',']).next().unwrap_or("");
                        out.push(format!("{lead}{}{lang}", c.to_string().repeat(3)));
                        continue;
                    }
                    out.push(format!("{lead}{}", c.to_string().repeat(3)));
                    let opt = |k: &str| chunk_opts.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                    if let Some(id) = opt("label") {
                        let kind = id.split('-').next().unwrap_or("").to_owned();
                        if let (Some(l), Some(cap)) = (by.get(&id), opt(&format!("{kind}-cap"))) {
                            out.push(String::new());
                            out.push(format!("{lead}**{} {}.** {cap}", word(&kind), l.number));
                        }
                    }
                    chunk_opts.clear();
                    continue;
                }
                out.push(format!("{lead}{}", l.text));
            }
            Where::Prose => {
                let t = l.text.trim();
                if t.starts_with(":::") {
                    let rest = t.trim_start_matches(':').trim();
                    if rest.is_empty() {
                        divs.pop();
                        continue;
                    }
                    // An opening: a callout or a numbered block reads as a
                    // quote with its name; any other div just opens.
                    let callout = rest.split(['.', ' ', '}']).find_map(|w| w.strip_prefix("callout-")).map(|k| {
                        let mut s = k.to_owned();
                        if let Some(f) = s.get_mut(0..1) {
                            f.make_ascii_uppercase();
                        }
                        s
                    });
                    let numbered = DEF.captures(rest).and_then(|c| by.get(&c[1]).map(|l| (c[1].to_owned(), l.number)));
                    let name = match (&callout, &numbered) {
                        (_, Some((id, n))) => Some(format!("{} {n}.", word(id.split('-').next().unwrap_or("")))),
                        (Some(k), None) => Some(k.clone()),
                        _ => None,
                    };
                    divs.push(name.is_some());
                    if let Some(n) = name {
                        out.push(format!("{lead}> **{n}**"));
                    }
                    continue;
                }
                // A figure: its number and caption, the path beside it.
                if let Some(c) = IMAGE.captures(l.text) {
                    let id = c.get(3).and_then(|a| DEF.captures(a.as_str())).map(|d| d[1].to_owned());
                    let num = id.as_ref().and_then(|i| by.get(i)).map(|l| format!("**Figure {}.** ", l.number)).unwrap_or_default();
                    out.push(format!("{lead}{num}{} · `{}`", swap_refs(&c[1], &by), &c[2]));
                    continue;
                }
                let mut s = l.text.to_owned();
                if t.starts_with('#') || t.starts_with("$$") {
                    // Heading attributes out of sight; an equation keeps its number.
                    let eq = DEF.captures(&s).filter(|c| c[1].starts_with("eq-")).and_then(|c| by.get(&c[1]).map(|l| l.number));
                    s = ATTRS.replace(&s, "").into_owned();
                    if let Some(n) = eq {
                        s = format!("{s}   ({n})");
                    }
                }
                out.push(format!("{lead}{}", swap_refs(&s, &by)));
            }
        }
    }
    out.join("\n")
}

// ── bringing a document in: Word, LaTeX, HTML … as Quarto ───────────────────

/// The Pandoc reader for a file Cove can bring in as a .qmd, by extension.
pub fn import_format(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "docx" => "docx",
        "odt" => "odt",
        "tex" | "latex" => "latex",
        "html" | "htm" => "html",
        "epub" => "epub",
        "rst" => "rst",
        "org" => "org",
        "ipynb" => "ipynb",
        _ => return None,
    })
}

/// A LaTeX-style label prefix as Quarto's: `tab:` is `tbl-`, `fig:` `fig-`.
fn quarto_kind(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "fig" => "fig",
        "tab" | "tbl" | "table" => "tbl",
        "eq" | "eqn" => "eq",
        "sec" | "ssec" | "subsec" | "chap" => "sec",
        "thm" => "thm",
        "lem" => "lem",
        "cor" => "cor",
        "prop" | "prp" => "prp",
        "def" => "def",
        "ex" | "exm" => "exm",
        "lst" => "lst",
        _ => return None,
    })
}

fn quarto_id(prefix: &str, rest: &str) -> Option<String> {
    let kind = quarto_kind(&prefix.to_ascii_lowercase())?;
    let id: String = rest.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect();
    let id = id.trim_matches('-');
    (!id.is_empty()).then(|| format!("{kind}-{id}"))
}

static LINKREF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:(?:Figure|Fig\.|Table|Tab\.|Section|Sec\.|Chapter|Equation|Eq\.|Theorem|Lemma|Corollary|Proposition|Definition|Example)[\s~\u{a0}]+)?\[[^\]]*\]\(#([A-Za-z]+):([^)\s]+)\)\{reference-type="(?:ref|eqref|autoref|cref)"[^}]*\}"#).unwrap()
});
static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{#([A-Za-z]+):([^\s}]+)").unwrap());

/// Pandoc's reading of LaTeX cross-references as Quarto's: `Figure
/// [1](#fig:a){reference-type="ref" …}` becomes `@fig-a`, `{#fig:a}` becomes
/// `{#fig-a}`, so the page numbers them. How many references it turned.
pub fn quartoize(text: &str) -> (String, usize) {
    let mut n = 0;
    let out = LINKREF.replace_all(text, |c: &regex_lite::Captures| match quarto_id(&c[1], &c[2]) {
        Some(id) => {
            n += 1;
            format!("@{id}")
        }
        None => c[0].to_owned(),
    });
    let out = LABEL.replace_all(&out, |c: &regex_lite::Captures| match quarto_id(&c[1], &c[2]) {
        Some(id) => format!("{{#{id}"),
        None => c[0].to_owned(),
    });
    (out.into_owned(), n)
}

static RAW_INLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`]+)`\{=latex\}").unwrap());
static LATEX_CMD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\([A-Za-z]+)").unwrap());

fn short(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 90 { format!("{}…", one.chars().take(89).collect::<String>()) } else { one }
}

/// What did not come across, one plain line each: what Pandoc said it
/// skipped or warned of (`log`, its --verbose output), and for LaTeX what a
/// second reading that keeps raw TeX (`raw`) found and the first one dropped.
pub fn import_notes(log: &str, raw: Option<&str>, refs: usize) -> Vec<String> {
    // Handled by the import itself: the title, references, labels, citations.
    const HANDLED: [&str; 14] = ["maketitle", "ref", "eqref", "autoref", "cref", "Cref", "pageref", "label", "cite", "citep", "citet", "noindent", "newpage", "clearpage"];
    let mut out: Vec<String> = Vec::new();
    let add = |s: String, out: &mut Vec<String>| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for l in log.lines() {
        let l = l.trim();
        if let Some(r) = l.strip_prefix("[INFO] Skipped ") {
            let what = r.split(" at input line").next().unwrap_or(r).trim_matches('\'');
            if !what.starts_with("</") {
                add(format!("left out: {}", short(what)), &mut out);
            }
        } else if let Some(r) = l.strip_prefix("[WARNING] ") {
            add(short(r), &mut out);
        }
    }
    if let Some(raw) = raw {
        let keep = |piece: &str| LATEX_CMD.captures(piece.trim()).is_none_or(|c| !HANDLED.contains(&&c[1]));
        for c in RAW_INLINE.captures_iter(raw) {
            if keep(&c[1]) {
                add(format!("left out: {}", short(&c[1])), &mut out);
            }
        }
        // Raw blocks: paragraphs that start with a TeX command.
        for para in raw.split("\n\n").map(str::trim).filter(|p| p.starts_with('\\') && !p.starts_with("\\[")) {
            if keep(para) {
                add(format!("left out: {}", short(para)), &mut out);
            }
        }
    }
    let total = out.len();
    if total > 25 {
        out.truncate(24);
        out.push(format!("and {} more", total - 24));
    }
    if refs > 0 {
        out.push(format!("{refs} cross-reference{} turned into Quarto's @fig- form, so the page numbers {}", if refs == 1 { "" } else { "s" }, if refs == 1 { "it" } else { "them" }));
    }
    out
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn latex_references_become_quartos() {
        let pandoc = "# Intro {#sec:intro}\n\nSee Figure [1](#fig:a){reference-type=\"ref\" reference=\"fig:a\"} and [2](#chap:x){reference-type=\"ref\" reference=\"chap:x\"} and [3](#foo:x){reference-type=\"ref\" reference=\"foo:x\"}.\n\n![Cap](a.png){#fig:a}\n";
        let (q, n) = quartoize(pandoc);
        // Pandoc writes LaTeX's Figure~\ref as a no-break space
        assert_eq!(quartoize("See Figure\u{a0}[1](#fig:a){reference-type=\"ref\" reference=\"fig:a\"}.").0, "See @fig-a.");
        assert_eq!(n, 2);
        assert!(q.contains("# Intro {#sec-intro}"));
        assert!(q.contains("See @fig-a and @sec-x and [3](#foo:x)"), "{q}");
        assert!(q.contains("{#fig-a}"));
        // the chapter it points at was never labelled, and the page says so
        assert_eq!(problems(&q).iter().map(|p| p.line).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn what_was_dropped_gets_one_line_each() {
        let log = "[INFO] Skipped '<video src=\"v.mp4\">' at input line 1 column 92\n[INFO] Skipped '</video>' at input line 1 column 111\n[WARNING] Could not fetch resource x.png\n";
        let raw = "\\maketitle\n\n# Intro\n\nSee Figure `\\ref{fig:a}`{=latex} and `\\textcolor{red}{x}`{=latex}.\n\n\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}\n";
        let n = import_notes(log, Some(raw), 1);
        assert_eq!(
            n,
            [
                "left out: <video src=\"v.mp4\">",
                "Could not fetch resource x.png",
                "left out: \\textcolor{red}{x}",
                "left out: \\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}",
                "1 cross-reference turned into Quarto's @fig- form, so the page numbers it",
            ]
        );
        assert_eq!(import_format("/a/Paper.DOCX"), Some("docx"));
        assert_eq!(import_format("/a/x.qmd"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "---\ntitle: \"Bites\"\nauthor: Ana\n---\n\n## Methods {#sec-methods}\n\nSee @fig-bites and @tbl-sum, and @sec-methods.\n\n```{r}\n#| label: fig-bites\n#| fig-cap: Bites per night\nhist(x)\n```\n\n```{r}\n#| label: tbl-sum\nsummary(x)\n```\n\n::: {.callout-note}\nA note with `@fig-none` in code.\n:::\n\n![A map](map.png){#fig-map}\n\n$$ y = x $$ {#eq-line}\n\n@eq-line, @fig-map and @fig-gone. Mail me at a@fig-x.com.\n";

    #[test]
    fn labels_are_numbered_in_reading_order() {
        let l = labels(DOC);
        let ids: Vec<_> = l.iter().map(|l| (l.id.as_str(), l.number)).collect();
        assert_eq!(ids, [("sec-methods", 1), ("fig-bites", 1), ("tbl-sum", 1), ("fig-map", 2), ("eq-line", 1)]);
        assert_eq!(l[0].title, "Methods");
    }

    #[test]
    fn problems_name_the_line_and_what_goes_wrong() {
        let p = problems(DOC);
        let lines: Vec<_> = p.iter().map(|p| p.line).collect();
        assert_eq!(lines, [17, 29], "{p:?}");
        assert!(p[0].text.starts_with("tbl-sum has no tbl-cap"));
        assert!(p[1].text.starts_with("@fig-gone points at nothing"));
        // the email and the inline code are not references
        assert!(!p.iter().any(|p| p.text.contains("fig-x") || p.text.contains("fig-none")));
        let twice = problems("![a](a.png){#fig-a}\n\n![b](b.png){#fig-a}\n");
        assert_eq!(twice, [Problem { line: 3, text: "fig-a is labelled twice (first on line 1): references go to the first".into() }]);
    }

    #[test]
    fn the_page_reads_like_the_render() {
        let p = page(DOC);
        assert!(p.starts_with("# Bites\n"), "{p}");
        assert!(p.contains("## Methods\n"));
        assert!(p.contains("See Figure 1 and Table 1, and Section “Methods”."));
        assert!(!p.contains("#| label"));
        assert!(p.contains("```r\nhist(x)\n```\n\n**Figure 1.** Bites per night"));
        assert!(p.contains("> **Note**\n> A note with `@fig-none` in code."));
        assert!(p.contains("**Figure 2.** A map · `map.png`"));
        assert!(p.contains("$$ y = x $$   (1)"));
        assert!(p.contains("Equation 1, Figure 2 and **?@fig-gone**. Mail me at a@fig-x.com."));
    }

    #[test]
    fn a_theorem_div_is_numbered() {
        let p = page("::: {#thm-a}\nAll is well.\n:::\n\nBy @thm-a.\n");
        assert_eq!(p, "> **Theorem 1.**\n> All is well.\n\nBy Theorem 1.");
    }
}
