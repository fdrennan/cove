//! Find, as RStudio has it (operator, 2026-10-20, a referral from
//! biomarker.ndexr.io: "Find in file (Ctrl/Cmd+F) ... Find in all files
//! (Ctrl/Cmd+Shift+F)"): one matcher for the editor's find bar (ide.rs) and
//! the host's search of a domain's files (host.rs `grep`) - plain text or a
//! regular expression, with or without case.

/// What is looked for.
pub struct Matcher {
    re: regex_lite::Regex,
    regex: bool,
}

impl Matcher {
    /// `query` as typed: a regular expression when `regex`, else the text
    /// itself; `case` matches case exactly.
    pub fn new(query: &str, case: bool, regex: bool) -> Result<Matcher, String> {
        Matcher::with_word(query, case, regex, false)
    }

    /// As `new`; `word`: only where the match is a whole word.
    pub fn with_word(query: &str, case: bool, regex: bool, word: bool) -> Result<Matcher, String> {
        if query.is_empty() {
            return Err("nothing to find".into());
        }
        let pat = if regex { query.to_owned() } else { regex_lite::escape(query) };
        let pat = if word { format!(r"\b(?:{pat})\b") } else { pat };
        // ^ and $ at each line, as a find in an editor means them.
        let pat = if case { format!("(?m){pat}") } else { format!("(?mi){pat}") };
        regex_lite::Regex::new(&pat).map(|re| Matcher { re, regex }).map_err(|e| format!("not a regular expression: {e}"))
    }

    /// Each match in `text` as byte ranges, at most `limit` (empty matches,
    /// which a pattern like `x*` makes everywhere, are left out).
    pub fn find_all(&self, text: &str, limit: usize) -> Vec<(usize, usize)> {
        self.re.find_iter(text).filter(|m| m.end() > m.start()).take(limit).map(|m| (m.start(), m.end())).collect()
    }

    /// What one match (`a..b` in `text`) becomes: `with` as typed, or with
    /// $1, ${name} filled in from the match for a regular expression.
    pub fn replacement(&self, text: &str, a: usize, b: usize, with: &str) -> String {
        if !self.regex {
            return with.to_owned();
        }
        match self.re.captures_at(text, a).filter(|c| c.get(0).is_some_and(|m| m.start() == a && m.end() == b)) {
            Some(c) => {
                let mut out = String::new();
                c.expand(with, &mut out);
                out
            }
            None => with.to_owned(),
        }
    }

    /// Every match replaced; the text and how many were.
    pub fn replace_all(&self, text: &str, with: &str) -> (String, usize) {
        let n = self.find_all(text, usize::MAX).len();
        let out = if self.regex { self.re.replace_all(text, with).into_owned() } else { self.re.replace_all(text, regex_lite::NoExpand(with)).into_owned() };
        (out, n)
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.re.find_iter(text).any(|m| m.end() > m.start())
    }
}

/// A pattern that matches where `name` is defined, in any of the languages a
/// project mixes - R (`name <- function`, `name = \(x)`), Python (`def`,
/// `class`), Rust (`fn`, `struct`, `enum`, `trait`, `type`, `mod`),
/// JavaScript and TypeScript (`function`, `class`, `const name =`) and Julia
/// (`function`, `name(x) =`) - for Go to definition (F12) over the project's
/// files with `Matcher` (case-sensitive, a regular expression). `name` may be
/// `pkg::name` or `mod.name`: the last part is what is defined.
pub fn definition_pattern(name: &str) -> String {
    let last = name.rsplit("::").next().unwrap_or(name);
    // R's names keep their dots (read.csv); elsewhere `np.mean` is an
    // attribute, defined as `mean`.
    let e = regex_lite::escape(last);
    let py = last.rsplit('.').next().unwrap_or(last);
    // `\b` needs a word character before it: Julia's `step!` ends in none.
    let b = if py.ends_with(|c: char| c.is_alphanumeric() || c == '_') { r"\b" } else { "" };
    let p = format!("{}{b}", regex_lite::escape(py));
    [
        format!(r"^[ \t]*`?{e}`?[ \t]*(?:<-|<<-|=)[ \t]*(?:function\b|\\\()"),
        format!(r"^[ \t]*(?:async[ \t]+)?(?:def|class)[ \t]+{p}"),
        format!(r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?(?:fn|struct|enum|trait|type|mod)[ \t]+{p}"),
        format!(r"^[ \t]*(?:export[ \t]+)?(?:default[ \t]+)?(?:async[ \t]+)?(?:function\*?|class)[ \t]+{p}"),
        format!(r"^[ \t]*(?:export[ \t]+)?(?:const|let|var)[ \t]+{p}[ \t]*="),
        format!(r"^[ \t]*function[ \t]+(?:[A-Za-z_][\w.]*\.)?{p}"),
        format!(r"^[ \t]*{p}\([^)\n]*\)[ \t]*=[^=]"),
    ]
    .join("|")
}

/// One entry of a file's outline: what it is called, its 1-based line, how
/// deep it sits (sections and headings by level, methods inside classes by
/// indentation), and what kind of thing it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub line: usize,
    pub depth: usize,
    pub kind: &'static str,
}

/// The outline of a file, by its extension: functions, classes and the like;
/// R's `# Section ----` comments; headings and named chunks in Markdown,
/// R Markdown and Quarto. What RStudio's document outline and function
/// jumper and PyCharm's Structure list show (ideas, not their code).
pub fn outline(path: &str, text: &str) -> Vec<Symbol> {
    use std::sync::OnceLock;
    struct Res {
        r_fn: regex_lite::Regex,
        r_section: regex_lite::Regex,
        py: regex_lite::Regex,
        rust: regex_lite::Regex,
        js: regex_lite::Regex,
        julia: regex_lite::Regex,
        heading: regex_lite::Regex,
        chunk: regex_lite::Regex,
    }
    static RES: OnceLock<Res> = OnceLock::new();
    let re = RES.get_or_init(|| {
        let r = |p: &str| regex_lite::Regex::new(p).expect("outline pattern");
        Res {
            r_fn: r(r"^([ \t]*)`?([A-Za-z.][\w.]*)`?[ \t]*(?:<-|<<-|=)[ \t]*(?:function\b|\\\()"),
            r_section: r(r"^[ \t]*(#+)[ \t]*([^#\-=\s].*?)[ \t]*(?:-{4,}|={4,}|#{4,})[ \t]*$"),
            py: r(r"^([ \t]*)(?:async[ \t]+)?(def|class)[ \t]+(\w+)"),
            rust: r(r"^([ \t]*)(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?(?:unsafe[ \t]+)?(fn|struct|enum|trait|impl|mod)[ \t]+(?:<[^>]*>[ \t]*)?([\w:]+)"),
            js: r(r"^([ \t]*)(?:export[ \t]+)?(?:default[ \t]+)?(?:async[ \t]+)?(?:(function)\*?[ \t]+(\w+)|(class)[ \t]+(\w+)|(?:const|let)[ \t]+(\w+)[ \t]*=[ \t]*(?:async[ \t]*)?(?:\([^)]*\)|\w+)[ \t]*=>)"),
            julia: r(r"^([ \t]*)(?:(function|macro)[ \t]+([\w.!]+)|(?:mutable[ \t]+)?(struct)[ \t]+(\w+)|(module)[ \t]+(\w+))"),
            heading: r(r"^(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$"),
            chunk: r(r"^[ \t]*```+[ \t]*\{[ \t]*(\w+)[ \t,]+([\w.-]+)"),
        }
    });
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let indent = |s: &str| s.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>() / 4;
    let mut out = Vec::new();
    let mut fenced = false;
    for (i, l) in text.lines().enumerate() {
        let line = i + 1;
        let push = |out: &mut Vec<Symbol>, name: &str, depth: usize, kind: &'static str| out.push(Symbol { name: name.trim().to_owned(), line, depth, kind });
        match ext.as_str() {
            "md" | "rmd" | "qmd" | "markdown" => {
                if let Some(c) = re.chunk.captures(l) {
                    push(&mut out, &format!("{} chunk: {}", &c[1], &c[2]), 3, "chunk");
                }
                if l.trim_start().starts_with("```") {
                    fenced = !fenced;
                    continue;
                }
                if !fenced {
                    if let Some(c) = re.heading.captures(l) {
                        push(&mut out, &c[2], c[1].len() - 1, "section");
                    }
                }
            }
            "r" => {
                if let Some(c) = re.r_fn.captures(l) {
                    push(&mut out, &c[2], indent(&c[1]), "function");
                } else if let Some(c) = re.r_section.captures(l) {
                    push(&mut out, &c[2], c[1].len().saturating_sub(1), "section");
                }
            }
            "py" => {
                if let Some(c) = re.py.captures(l) {
                    push(&mut out, &c[3], indent(&c[1]), if &c[2] == "class" { "class" } else { "function" });
                }
            }
            "rs" => {
                if let Some(c) = re.rust.captures(l) {
                    let kind = match &c[2] {
                        "fn" => "function",
                        "mod" => "module",
                        "impl" => "impl",
                        _ => "type",
                    };
                    push(&mut out, &c[3], indent(&c[1]), kind);
                }
            }
            "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" => {
                if let Some(c) = re.js.captures(l) {
                    let (name, kind) = match (c.get(3), c.get(5), c.get(6)) {
                        (Some(n), _, _) => (n.as_str(), "function"),
                        (_, Some(n), _) => (n.as_str(), "class"),
                        (_, _, Some(n)) => (n.as_str(), "function"),
                        _ => continue,
                    };
                    push(&mut out, name, indent(&c[1]), kind);
                }
            }
            "jl" => {
                if let Some(c) = re.julia.captures(l) {
                    let (name, kind) = match (c.get(3), c.get(5), c.get(7)) {
                        (Some(n), _, _) => (n.as_str(), "function"),
                        (_, Some(n), _) => (n.as_str(), "type"),
                        (_, _, Some(n)) => (n.as_str(), "module"),
                        _ => continue,
                    };
                    push(&mut out, name, indent(&c[1]), kind);
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{definition_pattern, outline, Matcher};

    #[test]
    fn go_to_definition_finds_definitions_not_uses() {
        let text = "x <- mean(y)\nsummarise_by <- function(df) {\n  summarise_by(df)\n}\nfit = \\(d) lm(d)\ndef load(path):\n    return load_raw(path)\nclass Model:\n    def fit(self):\n        pass\npub fn solve(a: u8) {}\nexport function draw(x) {}\nconst plot = (d) => d;\nfunction step!(s) end\nheat(x) = 2x\n";
        let lines = |name: &str| {
            let m = Matcher::new(&definition_pattern(name), true, true).unwrap();
            m.find_all(text, 50).iter().map(|(a, _)| text[..*a].matches('\n').count() + 1).collect::<Vec<_>>()
        };
        assert_eq!(lines("summarise_by"), [2], "the definition, not the call inside it");
        assert_eq!(lines("fit"), [5, 9], "R's `fit = \\(d)` and Python's `def fit`");
        assert_eq!(lines("load"), [6]);
        assert_eq!(lines("Model"), [8]);
        assert_eq!(lines("solve"), [11]);
        assert_eq!(lines("draw"), [12]);
        assert_eq!(lines("plot"), [13]);
        assert_eq!(lines("step!"), [14]);
        assert_eq!(lines("heat"), [15]);
        assert_eq!(lines("mean"), Vec::<usize>::new(), "used, never defined here");
        assert_eq!(lines("pkg::summarise_by"), [2]);
        assert_eq!(lines("self.fit"), [9], "an attribute: Python's method only");
    }

    #[test]
    fn outlines_follow_each_language() {
        let r = "# Data ----\nload <- function(p) read.csv(p)\n## Clean ----\nclean.df <- \\(d) d\nx <- 1\n";
        let names: Vec<(String, usize, usize)> = outline("a.R", r).into_iter().map(|s| (s.name, s.line, s.depth)).collect();
        assert_eq!(names, [("Data".into(), 1, 0), ("load".into(), 2, 0), ("Clean".into(), 3, 1), ("clean.df".into(), 4, 0)]);
        let py = "class Model:\n    def fit(self):\n        pass\nasync def main():\n    pass\n";
        let o = outline("m.py", py);
        assert_eq!(o.iter().map(|s| (s.name.as_str(), s.depth, s.kind)).collect::<Vec<_>>(), [("Model", 0, "class"), ("fit", 1, "function"), ("main", 0, "function")]);
        let qmd = "---\ntitle: x\n---\n# Intro\n```{r setup}\n# not a heading\n```\n## Method\n";
        let o = outline("r.qmd", qmd);
        assert_eq!(o.iter().map(|s| (s.name.as_str(), s.line)).collect::<Vec<_>>(), [("Intro", 4), ("r chunk: setup", 5), ("Method", 8)]);
        let rs = "pub struct Cell;\nimpl Cell {\n    pub fn new() -> Self { Cell }\n}\nasync fn run() {}\n";
        assert_eq!(outline("x.rs", rs).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Cell", "Cell", "new", "run"]);
        let js = "export function draw() {}\nclass Box {}\nconst f = async (x) => x;\n";
        assert_eq!(outline("a.js", js).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["draw", "Box", "f"]);
        let jl = "module Heat\nfunction step!(s)\nend\nmutable struct Plate\nend\n";
        assert_eq!(outline("h.jl", jl).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Heat", "step!", "Plate"]);
        assert!(outline("notes.txt", "def x(): pass").is_empty());
    }

    #[test]
    fn plain_text_is_literal_and_case_is_a_choice() {
        let m = Matcher::new("a.b", false, false).unwrap();
        assert_eq!(m.find_all("A.B axb a.b", 10), vec![(0, 3), (8, 11)]);
        let m = Matcher::new("a.b", true, false).unwrap();
        assert_eq!(m.find_all("A.B a.b", 10), vec![(4, 7)]);
        let m = Matcher::new("a.b", true, true).unwrap();
        assert_eq!(m.find_all("axb a.b", 10).len(), 2);
        assert!(Matcher::new("(", false, true).is_err());
        assert!(Matcher::new("x*", false, true).unwrap().find_all("abc", 10).is_empty());
    }
}

#[cfg(test)]
mod replace_tests {
    use super::Matcher;

    #[test]
    fn whole_words_and_replacements() {
        let m = Matcher::with_word("x", true, false, true).unwrap();
        assert_eq!(m.find_all("x <- max(x, xy)", 10), vec![(0, 1), (9, 10)]);
        assert_eq!(m.replace_all("x <- max(x, xy)", "$y").0, "$y <- max($y, xy)", "plain text is taken as typed");
        let r = Matcher::new(r"(\w+)\.csv", true, true).unwrap();
        let t = "read(a.csv); read(b.csv)";
        assert_eq!(r.replacement(t, 5, 10, "$1.parquet"), "a.parquet");
        assert_eq!(r.replace_all(t, "$1.parquet"), ("read(a.parquet); read(b.parquet)".to_owned(), 2));
    }
}
