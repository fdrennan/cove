//! The Tree tab's answer: a project's whole structure at once (operator,
//! 2026-12-15: "need to be able to see tree of files ... that upper level
//! display as well so we can meta program over files and folders").
//!
//! One walk, as the person, from the folder asked for. Files' rule for what
//! is left out (host.rs `listed`: dotfiles and what .gitignore lists, unless
//! `all`), with `.git` always left out. A linked folder is listed, never
//! entered, so a link loop ends.
//!
//! The walk reads level by level, a folder's entries all together, and stops
//! reading at `MAX` entries. Folders it had no room for are listed `unread`,
//! and every folder above them `partial`. It went depth first until
//! 2026-12-16, when svbt.ndexr.io's `src/manifest` (329,049 entries) used the
//! whole budget and `src/svbt` beside it was never shown ("not sure why the
//! svbt folder isnt shown in tree tab"). The answer is still in display
//! order: depth first, folders first, then by name.

use std::path::{Path, PathBuf};

use crate::api::{TreeEntry, TreeView};
use crate::host::ignore::Rules;

pub const MAX: usize = 20_000;

pub fn tree(path: &str, all: bool) -> Result<TreeView, String> {
    let root = crate::host::resolve(path)?.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    Ok(walk_root(&root, all, MAX))
}

/// One entry as the walk holds it: what it will answer, and its children.
struct Node {
    e: TreeEntry,
    kids: Vec<usize>,
}

fn walk_root(root: &Path, all: bool, max: usize) -> TreeView {
    let mut nodes: Vec<Node> = Vec::new();
    let mut top: Vec<usize> = Vec::new();
    // Folders to read, oldest first: (its node, or None for the root).
    let mut queue: std::collections::VecDeque<(Option<usize>, PathBuf, Rules)> = Default::default();
    queue.push_back((None, root.to_path_buf(), Rules::for_dir(root)));
    while let Some((at, dir, rules)) = queue.pop_front() {
        if nodes.len() >= max {
            // No room: this folder and every one still waiting stay unread.
            if let Some(i) = at {
                nodes[i].e.unread = true;
            }
            continue;
        }
        let (depth, rel) = match at {
            Some(i) => (nodes[i].e.depth + 1, format!("{}/", nodes[i].e.path)),
            None => (0, String::new()),
        };
        let Ok(kids) = crate::host::listed(&dir, all, &rules) else { continue };
        // A folder's entries go in together, so one may pass MAX; one so big
        // it would pass it twice over waits to be opened instead.
        if let (Some(i), true) = (at, nodes.len() + kids.len() > 2 * max) {
            nodes[i].e.unread = true;
            continue;
        }
        for k in kids.into_iter().filter(|k| k.name != ".git") {
            let modified = k.meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            let is_dir = k.meta.is_dir();
            let i = nodes.len();
            nodes.push(Node {
                e: TreeEntry { path: format!("{rel}{}", k.name), dir: is_dir, bytes: if is_dir { 0 } else { k.meta.len() }, files: 0, depth, modified, link: k.link, ..Default::default() },
                kids: Vec::new(),
            });
            match at {
                Some(p) => nodes[p].kids.push(i),
                None => top.push(i),
            }
            if is_dir && !k.link {
                let d = dir.join(&k.name);
                let r = rules.child(&d);
                queue.push_back((Some(i), d, r));
            }
        }
    }
    // Totals from the bottom up: a child always comes after its folder.
    for i in (0..nodes.len()).rev() {
        let (mut bytes, mut files, mut partial) = (0u64, 0u32, nodes[i].e.unread);
        for &k in &nodes[i].kids {
            let c = &nodes[k].e;
            bytes += c.bytes;
            files += if c.dir { c.files } else { 1 };
            partial |= c.partial;
        }
        if nodes[i].e.dir {
            nodes[i].e.bytes = bytes;
            nodes[i].e.files = files;
            nodes[i].e.partial = partial;
        }
    }
    let mut v = TreeView { root: root.display().to_string(), ..Default::default() };
    for &i in &top {
        let c = &nodes[i].e;
        v.bytes += c.bytes;
        v.files += if c.dir { c.files } else { 1 };
        v.cut |= c.partial;
    }
    // Display order: depth first, each folder's entries as listed.
    let mut stack: Vec<usize> = top.into_iter().rev().collect();
    while let Some(i) = stack.pop() {
        stack.extend(nodes[i].kids.iter().rev());
        v.entries.push(nodes[i].e.clone());
    }
    v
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
        assert!(!v.cut && !v.entries.iter().any(|e| e.unread || e.partial));
        // Everything, .git aside.
        let all = walk_root(&d, true, MAX);
        assert!(all.entries.iter().any(|e| e.path == "target/big.bin") && all.entries.iter().any(|e| e.path == ".env"));
        assert!(!all.entries.iter().any(|e| e.path.starts_with(".git/") || e.path == ".git"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// svbt.ndexr.io, 2026-12-16: one huge folder no longer hides its
    /// neighbours or the project's own files.
    #[test]
    fn a_huge_folder_is_left_unread_and_its_neighbours_are_still_shown() {
        let d = std::env::temp_dir().join(format!("cove-tree-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for i in 0..30 {
            let p = d.join(format!("src/manifest/lane/{i}/x.R"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "1").unwrap();
        }
        for f in ["src/svbt/run.sh", "src/svbt.sh", "module.r"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "1").unwrap();
        }
        let v = walk_root(&d, false, 8);
        let has = |p: &str| v.entries.iter().find(|e| e.path == p);
        for p in ["src", "module.r", "src/manifest", "src/svbt", "src/svbt.sh", "src/svbt/run.sh", "src/manifest/lane"] {
            assert!(has(p).is_some(), "{p} missing: {:?}", v.entries.iter().map(|e| &e.path).collect::<Vec<_>>());
        }
        assert!(v.cut);
        assert!(has("src").unwrap().partial && !has("src/svbt").unwrap().partial);
        // lane's 30 entries would pass twice the budget: it waits to be opened.
        assert!(has("src/manifest/lane").unwrap().unread && !v.entries.iter().any(|e| e.path.starts_with("src/manifest/lane/")));
        // Still display order: a folder, then what is in it, then the next.
        let at = |p: &str| v.entries.iter().position(|e| e.path == p).unwrap();
        assert!(at("src") < at("src/manifest") && at("src/manifest") < at("src/svbt") && at("src/svbt") < at("src/svbt.sh") && at("src/svbt.sh") < at("module.r"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
