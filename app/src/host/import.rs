//! Bring a Word, LaTeX, HTML … file in as a Quarto document beside it, with
//! one plain line for each thing that did not come across (the idea is
//! Enscribe's; project/manuscript.rs has the reading and the notes). The
//! stack's Pandoc does the conversion; nothing is downloaded.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::api::{shell_quote, Imported};
use crate::project::manuscript;

/// `<stem>.qmd`, or `<stem>-imported.qmd`, `-imported-2` … when taken: an
/// import never writes over a file.
fn free_name(dir: &Path, stem: &str) -> PathBuf {
    let mut names = vec![format!("{stem}.qmd"), format!("{stem}-imported.qmd")];
    names.extend((2..100).map(|n| format!("{stem}-imported-{n}.qmd")));
    names.into_iter().map(|n| dir.join(n)).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{stem}-imported-{}.qmd", std::process::id())))
}

fn pandoc(dir: &Path, args: &str) -> Result<(bool, String, String), String> {
    let stack = super::use_sh().map(|u| format!(". {} >/dev/null 2>&1; ", shell_quote(&u.display().to_string()))).unwrap_or_default();
    let cmd = format!(
        "cd {} || exit 1; {stack}command -v pandoc >/dev/null || ml Pandoc >/dev/null 2>&1; \
         command -v pandoc >/dev/null || {{ echo 'no pandoc: the stack is not mounted here' >&2; exit 127; }}; \
         timeout 120 pandoc {args}",
        shell_quote(&dir.display().to_string())
    );
    let o = Command::new("bash").arg("-c").arg(cmd).output().map_err(|e| format!("pandoc: {e}"))?;
    Ok((o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()))
}

pub fn import(path: &str) -> Result<Imported, String> {
    let file = super::resolve(path)?;
    let name = file.display().to_string();
    let from = manuscript::import_format(&name).ok_or_else(|| format!("{name}: Cove brings in .docx, .odt, .tex, .html, .epub, .rst, .org and .ipynb"))?;
    let dir = file.parent().filter(|d| d.is_dir()).ok_or_else(|| format!("{name}: no such folder"))?.to_path_buf();
    let short = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "imported".into());
    let out = free_name(&dir, &stem);
    let media = format!("{stem}_files");
    let q = shell_quote;
    let (ok, _, log) = pandoc(&dir, &format!("-f {from} -t markdown -s --wrap=none --verbose --extract-media={} -o {} {}", q(&media), q(&out.display().to_string()), q(&short)))?;
    if !ok {
        let why: Vec<&str> = log.lines().filter(|l| !l.starts_with("[INFO]")).collect();
        return Err(format!("{short}: {}", why[why.len().saturating_sub(4)..].join(" · ")));
    }
    let text = std::fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (text, refs) = manuscript::quartoize(&text);
    std::fs::write(&out, &text).map_err(|e| format!("{}: {e}", out.display()))?;
    // LaTeX that Pandoc does not know is dropped without a word; a second
    // reading that keeps it as raw TeX names each piece.
    let raw = if from == "latex" { pandoc(&dir, &format!("-f latex+raw_tex -t markdown --wrap=none {}", q(&short)))?.1 } else { String::new() };
    let notes = manuscript::import_notes(&log, (from == "latex").then_some(raw.as_str()), refs);
    Ok(Imported { path: out.display().to_string(), notes })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_taken_name_is_never_written_over() {
        let t = std::env::temp_dir().join(format!("cove-import-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        assert_eq!(super::free_name(&t, "paper"), t.join("paper.qmd"));
        std::fs::write(t.join("paper.qmd"), "").unwrap();
        assert_eq!(super::free_name(&t, "paper"), t.join("paper-imported.qmd"));
        std::fs::remove_dir_all(&t).unwrap();
    }

    /// The stack's Pandoc on a LaTeX file: the references turn into Quarto's,
    /// the tikz picture Pandoc drops is named. Needs the stack mounted.
    #[test]
    #[ignore]
    fn latex_comes_in_with_what_it_lost() {
        let t = std::env::temp_dir().join(format!("cove-import-live-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("t.tex"), "\\documentclass{article}\\title{T}\\begin{document}\\maketitle\\section{Intro}\\label{sec:intro}\nSee Figure~\\ref{fig:a}. \\begin{figure}\\includegraphics{a.png}\\caption{Cap}\\label{fig:a}\\end{figure}\n\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}\n\\end{document}\n").unwrap();
        // A real 1x1 PNG: without the file Pandoc writes an HTML placeholder.
        std::fs::write(t.join("a.png"), [0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]).unwrap();
        let r = super::import(&t.join("t.tex").display().to_string()).unwrap();
        let text = std::fs::read_to_string(&r.path).unwrap();
        assert!(text.contains("See @fig-a."), "{text}");
        assert!(r.notes.iter().any(|n| n.contains("tikzpicture")), "{:?}", r.notes);
        assert!(crate::project::manuscript::problems(&text).is_empty(), "{text}");
        std::fs::remove_dir_all(&t).unwrap();
    }
}
