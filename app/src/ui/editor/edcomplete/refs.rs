//! Quarto cross-references and citations in a document's prose (referral
//! #1124, prozen.ndexr.io): after `@` the labels the file defines and the
//! keys of the .bib files its front matter names. A mistyped one is found
//! only after a full render, as `?@fig-x` in the output; the file itself
//! holds the answer, so no language server is needed.

/// The kinds Quarto cross-references, by their label's prefix.
const KINDS: [(&str, &str); 6] = [("fig", "figure"), ("tbl", "table"), ("sec", "section"), ("eq", "equation"), ("lst", "listing"), ("thm", "theorem")];

/// The reference the cursor ends, `@fig-a` or `[@smith`: the column after
/// its `@`, and what was typed of it. An address (me@x.org) is none.
pub(super) fn at(before: &[char]) -> Option<usize> {
    let n = before.iter().rev().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')).count();
    let at = before.len().checked_sub(n + 1)?;
    if before[at] != '@' || at > 0 && (before[at - 1].is_alphanumeric() || before[at - 1] == '_') {
        return None;
    }
    Some(at + 1)
}

/// Every label the document defines (`#| label: fig-x`, `{#sec-x}`), with
/// what it labels, in the order they come.
pub(super) fn labels(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |l: &str| {
        let l = l.trim().trim_matches(|c| c == '"' || c == '\'');
        let kind = l.split_once('-').and_then(|(p, rest)| KINDS.iter().find(|(k, _)| *k == p && !rest.is_empty()));
        if let Some((_, word)) = kind {
            if !out.iter().any(|(o, _)| o == l) {
                out.push((l.to_owned(), (*word).to_owned()));
            }
        }
    };
    for line in text.lines() {
        if let Some(v) = line.trim_start().strip_prefix("#|").map(str::trim_start).and_then(|r| r.strip_prefix("label:")) {
            add(v);
        }
        let mut rest = line;
        while let Some(i) = rest.find("{#") {
            rest = &rest[i + 2..];
            add(rest.split(|c: char| c.is_whitespace() || c == '}').next().unwrap_or(""));
        }
    }
    out
}

/// The .bib files the front matter names, as written: `bibliography: a.bib`,
/// `[a.bib, b.bib]`, or a `- a.bib` list under it.
pub(super) fn bibliographies(text: &str) -> Vec<String> {
    let Some(front) = text.strip_prefix("---\n").and_then(|t| t.split("\n---").next()) else { return Vec::new() };
    let clean = |s: &str| s.trim().trim_matches(|c| c == '"' || c == '\'').to_owned();
    let mut lines = front.lines().skip_while(|l| !l.starts_with("bibliography:"));
    let Some(first) = lines.next() else { return Vec::new() };
    let value = first["bibliography:".len()..].trim();
    if !value.is_empty() {
        return value.trim_start_matches('[').trim_end_matches(']').split(',').map(clean).filter(|s| !s.is_empty()).collect();
    }
    lines.map_while(|l| l.trim_start().strip_prefix("- ").map(clean)).filter(|s| !s.is_empty()).collect()
}

/// A .bib file's citation keys: `@article{smith2020,`.
pub(super) fn bib_keys(bib: &str) -> Vec<String> {
    bib.split('@')
        .skip(1)
        .filter_map(|e| {
            let (kind, rest) = e.split_once('{')?;
            let kind = kind.trim().to_ascii_lowercase();
            if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphabetic()) || matches!(kind.as_str(), "comment" | "string" | "preamble") {
                return None;
            }
            let key = rest.split(',').next()?.trim();
            (!key.is_empty() && !key.contains(char::is_whitespace)).then(|| key.to_owned())
        })
        .collect()
}

/// Where a .bib named in `doc`'s front matter is: beside the document.
pub(super) fn beside(doc: &str, bib: &str) -> String {
    if bib.starts_with('/') {
        return bib.to_owned();
    }
    match doc.rfind('/') {
        Some(i) => format!("{}/{bib}", &doc[..i]),
        None => bib.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_is_found_after_its_at_and_an_address_is_not() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(at(&c("as @fig-")), Some(4));
        assert_eq!(at(&c("see [@smi")), Some(6));
        assert_eq!(at(&c("@")), Some(1));
        assert_eq!(at(&c("mail me@x.org")), None);
        assert_eq!(at(&c("no at here")), None);
    }

    #[test]
    fn labels_citations_and_the_bib_files() {
        let doc = "---\ntitle: x\nbibliography:\n  - refs.bib\n  - \"more.bib\"\n---\n\n## Intro {#sec-intro}\n\n```{r}\n#| label: fig-penguins\nplot(1)\n```\n\n$$x$$ {#eq-one}\n```{r}\n#| label: setup\n#| label: fig-penguins\n```\n";
        assert_eq!(
            labels(doc),
            vec![("sec-intro".into(), "section".into()), ("fig-penguins".into(), "figure".into()), ("eq-one".into(), "equation".into())]
        );
        assert_eq!(bibliographies(doc), vec!["refs.bib", "more.bib"]);
        assert_eq!(bibliographies("---\nbibliography: [a.bib, 'b.bib']\n---\n"), vec!["a.bib", "b.bib"]);
        assert_eq!(bibliographies("---\nbibliography: refs.bib\n---\n"), vec!["refs.bib"]);
        assert!(bibliographies("no front matter").is_empty());
        let bib = "@string{x = \"y\"}\n@Article{smith2020,\n title={A}}\n@book{ doe_1999 , title={B}}\n% joe@x.org\n";
        assert_eq!(bib_keys(bib), vec!["smith2020", "doe_1999"]);
        assert_eq!(beside("/p/docs/index.qmd", "refs.bib"), "/p/docs/refs.bib");
    }
}
