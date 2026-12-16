//! The Tree tab's answer: a project's whole structure at once (operator,
//! 2026-12-15: "need to be able to see tree of files ... that upper level
//! display as well so we can meta program over files and folders").
//!
//! One walk, as the person, from the folder asked for: every folder and file
//! in depth-first order (folders first, then names, as Files sorts them),
//! each folder with the files and bytes under it. Files' rules for what is
//! left out: dotfiles and the names a folder's .gitignore lists, unless
//! `all`; `.git` always. A linked folder is listed, never entered, so a link
//! loop ends. At most `MAX` entries: a project that big says it was cut.

use std::path::Path;

use crate::api::{TreeEntry, TreeView};

pub const MAX: usize = 20_000;

pub fn tree(path: &str, all: bool) -> Result<TreeView, String> {
    let root = crate::host::resolve(path)?.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    Ok(walk_root(&root, all, MAX))
}

fn walk_root(root: &Path, all: bool, max: usize) -> TreeView {
    let mut v = TreeView { root: root.display().to_string(), ..Default::default() };
    let (bytes, files) = walk(root, "", 0, all, max, &mut v);
    v.bytes = bytes;
    v.files = files;
    v
}

/// The entries under `dir` (named `rel` from the root) into `v`; answers the
/// bytes and files under it.
fn walk(dir: &Path, rel: &str, depth: u16, all: bool, max: usize, v: &mut TreeView) -> (u64, u32) {
    let Ok(rd) = std::fs::read_dir(dir) else { return (0, 0) };
    let ignored = if all { Default::default() } else { crate::host::ignored_names(dir) };
    let mut kids: Vec<(String, std::fs::Metadata, bool)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == ".git" || (!all && (name.starts_with('.') || ignored.contains(&name))) {
                return None;
            }
            let link = e.file_type().ok()?.is_symlink();
            let m = std::fs::metadata(e.path()).or_else(|_| e.metadata()).ok()?;
            Some((name, m, link))
        })
        .collect();
    kids.sort_by(|a, b| b.1.is_dir().cmp(&a.1.is_dir()).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    let (mut bytes, mut files) = (0u64, 0u32);
    for (name, m, link) in kids {
        if v.entries.len() >= max {
            v.cut = true;
            break;
        }
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        let at = v.entries.len();
        v.entries.push(TreeEntry { path: path.clone(), dir: m.is_dir(), bytes: if m.is_dir() { 0 } else { m.len() }, files: 0, depth, modified, link });
        if m.is_dir() {
            if !link {
                let (b, f) = walk(&dir.join(&name), &path, depth + 1, all, max, v);
                v.entries[at].bytes = b;
                v.entries[at].files = f;
                bytes += b;
                files += f;
            }
        } else {
            bytes += m.len();
            files += 1;
        }
    }
    (bytes, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_project_in_order_with_what_is_under_each_folder() {
        let d = std::env::temp_dir().join(format!("cove-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in ["src/app/main.rs", "src/lib.rs", "README.md", "target/big.bin", ".env", ".git/HEAD"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "12345").unwrap();
        }
        std::fs::write(d.join(".gitignore"), "target/\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&d, d.join("src/loop")).unwrap();
        let v = walk_root(&d, false, MAX);
        let paths: Vec<_> = v.entries.iter().map(|e| (e.path.as_str(), e.depth)).collect();
        let mut want = vec![("src", 0), ("src/app", 1), ("src/app/main.rs", 2), ("src/loop", 1), ("src/lib.rs", 1), ("README.md", 0)];
        if !cfg!(unix) {
            want.retain(|(p, _)| *p != "src/loop");
        }
        assert_eq!(paths, want);
        let src = &v.entries[0];
        assert_eq!((src.files, src.bytes), (2, 10));
        assert_eq!((v.files, v.bytes), (3, 15));
        // Everything, .git aside.
        let all = walk_root(&d, true, MAX);
        assert!(all.entries.iter().any(|e| e.path == "target/big.bin") && all.entries.iter().any(|e| e.path == ".env"));
        assert!(!all.entries.iter().any(|e| e.path.starts_with(".git/") || e.path == ".git"));
        // Cut at the cap, and says so.
        let cut = walk_root(&d, true, 2);
        assert!(cut.cut && cut.entries.len() == 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
