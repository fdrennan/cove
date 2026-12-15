//! A Quarto, R Markdown or Markdown document as panache reads it
//! (jolars/panache, MIT; operator 2026-12-14: "Panache now, q2 after its
//! release"). One lossless parse gives every executable chunk with its byte
//! range, language, label and options: chunks inside a callout or a list,
//! fences of four backticks or tildes and ```` ```{r} ```` written inside a
//! plain block as an example all come out right, which the line scanner this
//! replaces could not do.
//!
//! Cove's `Chunk` keeps its 0-based lines (header, body, end) so the editor
//! and Run All work as before.

use panache_parser::syntax::{AstNode, CodeBlock};
use panache_parser::{parse, Flavor, ParserOptions};

use crate::api::Lang;

/// One executable chunk of a document: ```{r}, ```{python label}, ```{bash}.
/// Lines are 0-based: the header, the body's first line, and `end` (the
/// closing fence, or the line count when it never closes).
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub engine: String,
    pub lang: Option<Lang>,
    pub header: usize,
    pub body: usize,
    pub end: usize,
    pub closed: bool,
    /// `eval=FALSE` in the header, or `#| eval: false` in the body: Run All
    /// leaves it out, as render does.
    pub eval: bool,
    /// `{r name}`, `label=name` or `#| label: name`; "" when unnamed.
    pub label: String,
}

/// The flavour a file is read as: R Markdown for .Rmd, Quarto otherwise
/// (Quarto's reading is a superset of plain Markdown's).
fn flavor(path: &str) -> Flavor {
    if path.to_ascii_lowercase().ends_with(".rmd") {
        Flavor::RMarkdown
    } else {
        Flavor::Quarto
    }
}

/// Every executable chunk, in order. A plain ``` block (no braces) is code to
/// show, not to run, and is not a chunk.
pub fn chunks(text: &str) -> Vec<Chunk> {
    chunks_as(text, "")
}

pub fn chunks_as(text: &str, path: &str) -> Vec<Chunk> {
    let root = parse(text, Some(ParserOptions::for_flavor(flavor(path))));
    let starts = line_starts(text);
    let line = |byte: usize| starts.partition_point(|&s| s <= byte).saturating_sub(1);
    let lines = starts.len();
    let blocks: Vec<CodeBlock> = root.descendants().filter_map(CodeBlock::cast).collect();
    let past = blocks.iter().map(|b| line(usize::from(b.syntax().text_range().end()).saturating_sub(1)) + 1).max().unwrap_or(0);
    let mut out: Vec<Chunk> = blocks
        .iter()
        .filter_map(|b| b.executable_cell())
        .map(|cell| {
            let range = cell.text_range();
            let (from, to) = (usize::from(range.start()), usize::from(range.end()));
            let header = line(from);
            // The block's last line is its closing fence when it has one.
            let last = line(to.saturating_sub(1).max(from));
            let closing = text.get(starts[last]..to).map(str::trim).is_some_and(|l| l.starts_with("```") || l.starts_with("~~~"));
            let closed = last > header && closing;
            let end = if closed { last } else { lines };
            let engine = cell.language().unwrap_or_default().to_ascii_lowercase();
            let mut eval = true;
            for o in cell.option_declarations() {
                if o.key().is_some_and(|k| k.eq_ignore_ascii_case("eval")) {
                    let v = o.cooked_value().map(|v| v.to_string()).unwrap_or_default();
                    if matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "f" | "no") {
                        eval = false;
                    }
                }
            }
            let label = cell.labels().first().map(|l| l.value().to_owned()).unwrap_or_default();
            Chunk { lang: Lang::of_engine(&engine), engine, header, body: header + 1, end, closed, eval, label }
        })
        .collect();
    // A chunk still being written at the end of the document has no closing
    // fence, so to pandoc (and panache) it is prose. Cove runs it anyway, as
    // it always has: the last ```{engine} past every code block.
    let text_lines: Vec<&str> = text.split('\n').collect();
    if let Some(n) = (past..text_lines.len()).rev().find(|&n| text_lines[n].trim_start().starts_with("```{")) {
        let spec = text_lines[n].trim_start().trim_start_matches("```{");
        let engine = spec.split([' ', ',', '}']).next().unwrap_or("").trim().to_ascii_lowercase();
        if !engine.is_empty() {
            out.push(Chunk { lang: Lang::of_engine(&engine), engine, header: n, body: n + 1, end: lines, closed: false, eval: true, label: String::new() });
        }
    }
    out
}

/// A chunk's code, by its lines.
pub fn chunk_code(text: &str, c: &Chunk) -> String {
    text.split('\n').skip(c.body).take(c.end.saturating_sub(c.body)).collect::<Vec<_>>().join("\n")
}

/// The byte offset where each line starts.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

/// The chunks Run above runs: every one that ends before `row`, that render
/// would run.
pub fn above(chunks: &[Chunk], row: usize) -> Vec<&Chunk> {
    chunks.iter().filter(|c| c.eval && c.end < row).collect()
}

/// The chunks Run below runs: the one holding `row` and every one after it.
pub fn below(chunks: &[Chunk], row: usize) -> Vec<&Chunk> {
    chunks.iter().filter(|c| c.eval && c.end >= row).collect()
}

/// What Insert chunk writes at the cursor: a fenced chunk of `engine` with an
/// empty line to type on, and the cursor's place in it (chars from the start
/// of what is inserted). A cursor mid-line gets the chunk on lines of its own.
pub fn new_chunk(engine: &str, mid_line: bool) -> (String, usize) {
    let lead = if mid_line { "\n" } else { "" };
    let head = format!("{lead}```{{{engine}}}\n");
    let at = head.chars().count();
    (format!("{head}\n```\n"), at)
}

/// Insert chunk at the cursor: what the selection held is replaced, the
/// chunk goes on lines of its own, and the cursor waits on its empty line.
pub fn insert_chunk(text: &str, anchor: usize, cursor: usize, engine: &str) -> (String, usize) {
    let (a, b) = (anchor.min(cursor), anchor.max(cursor));
    let chars: Vec<char> = text.chars().collect();
    let mid_line = a > 0 && chars.get(a - 1).is_some_and(|c| *c != '\n');
    let (block, at) = new_chunk(engine, mid_line);
    let after_needs_break = chars.get(b).is_some_and(|c| *c != '\n');
    let block = if after_needs_break { block } else { block.trim_end_matches('\n').to_owned() };
    let mut out: String = chars[..a].iter().collect();
    out.push_str(&block);
    out.extend(&chars[b.min(chars.len())..]);
    (out, a + at)
}

/// The language most chunks of the document are in (what Insert chunk
/// offers first), R when there are none.
pub fn main_engine(chunks: &[Chunk]) -> String {
    let mut n: Vec<(String, usize)> = Vec::new();
    for c in chunks {
        match n.iter_mut().find(|(e, _)| *e == c.engine) {
            Some(e) => e.1 += 1,
            None => n.push((c.engine.clone(), 1)),
        }
    }
    n.into_iter().max_by_key(|(_, k)| *k).map_or("r".to_owned(), |(e, _)| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_carry_their_language_and_skip_plain_code() {
        let doc = "---\ntitle: x\n---\n\n```{r setup, include=FALSE}\nlibrary(x)\n```\n\n```python\nnot a chunk\n```\n\n```{python}\n#| eval: false\nimport os\n```\n```{julia}\n1\n```\n```{bash}\nls";
        let c = chunks(doc);
        assert_eq!(c.iter().map(|c| c.engine.as_str()).collect::<Vec<_>>(), ["r", "python", "julia", "bash"]);
        assert_eq!(c[0].lang, Some(Lang::R));
        assert_eq!(c[0].label, "setup");
        assert_eq!(chunk_code(doc, &c[0]), "library(x)");
        assert!(c[0].eval && !c[1].eval, "#| eval: false is honoured");
        assert_eq!(c[2].lang, Some(Lang::Julia));
        assert!(!c[3].closed);
        assert_eq!(chunk_code(doc, &c[3]), "ls");
    }

    #[test]
    fn what_the_line_scanner_missed() {
        // A chunk in a callout, a four-backtick fence, an example ```{r}
        // inside a plain block, and a #| label.
        let doc = "::: {.callout-note}\n```{r}\n#| label: fig-a\nplot(1)\n```\n:::\n\n````{python}\nx = 1\n````\n\n```markdown\n```{r}\nnot run\n```\n```\n";
        let c = chunks(doc);
        assert_eq!(c.iter().map(|c| c.engine.as_str()).collect::<Vec<_>>(), ["r", "python"], "{c:?}");
        assert_eq!(c[0].label, "fig-a");
        assert_eq!(chunk_code(doc, &c[0]), "#| label: fig-a\nplot(1)");
        assert_eq!(chunk_code(doc, &c[1]), "x = 1");
    }

    #[test]
    fn eval_off_in_the_header() {
        let c = chunks("```{r, eval=FALSE}\n1\n```\n```{r eval = F}\n2\n```\n```{r}\n3\n```\n");
        assert_eq!(c.iter().map(|c| c.eval).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn run_above_and_below_pick_the_right_chunks() {
        let doc = "```{r}\na\n```\n\ntext\n\n```{r}\nb\n```\n\n```{r}\nc\n```\n";
        let c = chunks(doc);
        let row_in_b = 7;
        assert_eq!(above(&c, row_in_b).iter().map(|c| chunk_code(doc, c)).collect::<Vec<_>>(), ["a"]);
        assert_eq!(below(&c, row_in_b).iter().map(|c| chunk_code(doc, c)).collect::<Vec<_>>(), ["b", "c"]);
        // Between chunks, in prose: above is everything before, below everything after.
        assert_eq!(above(&c, 4).len(), 1);
        assert_eq!(below(&c, 4).len(), 2);
    }

    #[test]
    fn insert_chunk_puts_the_cursor_inside() {
        assert_eq!(new_chunk("r", false), ("```{r}\n\n```\n".to_owned(), 7));
        assert_eq!(new_chunk("python", true), ("\n```{python}\n\n```\n".to_owned(), 13));
        assert_eq!(main_engine(&chunks("```{python}\n1\n```\n```{python}\n2\n```\n```{r}\n3\n```\n")), "python");
        assert_eq!(main_engine(&[]), "r");
        let (t, at) = insert_chunk("intro\n\nrest", 6, 6, "r");
        assert_eq!(t, "intro\n```{r}\n\n```\nrest");
        assert_eq!((at, t.chars().nth(at)), (13, Some('\n')));
        assert_eq!(insert_chunk("ab", 1, 1, "python").0, "a\n```{python}\n\n```\nb");
    }
}
