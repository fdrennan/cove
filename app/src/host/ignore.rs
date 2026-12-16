//! What Files and Tree leave out: everything a project's .gitignore files
//! list, by git's own rules - globs, `dir/`, `a/b`, `**` and `!` (operator,
//! 2026-12-16, asked whether to follow the full patterns: "Yes, follow
//! them"). Until then only plain names hid anything, so svbt.ndexr.io's
//! `manifest/*/build/` showed 18,000 build files and Tree ran out of room
//! before it reached `src/svbt`.
//!
//! The rules for a folder are the chain of .gitignore files from its
//! repository's root (the nearest folder above holding `.git`, or the folder
//! itself when there is none) down to it. The deepest file that says
//! anything about a name decides, as in git.

use std::path::{Path, PathBuf};

use ::ignore::gitignore::{Gitignore, GitignoreBuilder};
use ::ignore::Match;

#[derive(Clone, Default)]
pub struct Rules(Vec<Gitignore>);

impl Rules {
    /// The rules in force in `dir`.
    pub fn for_dir(dir: &Path) -> Rules {
        let root = dir.ancestors().find(|a| a.join(".git").exists()).unwrap_or(dir);
        let mut chain: Vec<PathBuf> = dir.ancestors().take_while(|a| *a != root).map(Path::to_path_buf).collect();
        chain.push(root.to_path_buf());
        chain.reverse();
        let mut r = Rules::default();
        for d in chain {
            r.push(&d);
        }
        r
    }

    /// The rules in `dir`, a folder inside the one these are for.
    pub fn child(&self, dir: &Path) -> Rules {
        let mut r = self.clone();
        r.push(dir);
        r
    }

    fn push(&mut self, dir: &Path) {
        let file = dir.join(".gitignore");
        if !file.is_file() {
            return;
        }
        let mut b = GitignoreBuilder::new(dir);
        // A line git would refuse is skipped; the rest still count.
        let _ = b.add(&file);
        if let Ok(g) = b.build() {
            self.0.push(g);
        }
    }

    /// Whether git leaves `path` out.
    pub fn hides(&self, path: &Path, is_dir: bool) -> bool {
        for g in self.0.iter().rev() {
            match g.matched(path, is_dir) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => {}
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_s_own_rules_from_the_repository_root_down() {
        let d = std::env::temp_dir().join(format!("cove-ignore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in [".git/HEAD", "src/manifest/a/build/x.o", "src/manifest/a/ok.R", "src/run.log", "src/keep.log", "src/build", "src/deep/tmp.bin"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "1").unwrap();
        }
        std::fs::write(d.join(".gitignore"), "*.log\n!keep.log\n").unwrap();
        std::fs::write(d.join("src/.gitignore"), "manifest/*/build/\n").unwrap();
        std::fs::write(d.join("src/deep/.gitignore"), "*.bin\n").unwrap();

        let src = Rules::for_dir(&d.join("src"));
        assert!(src.hides(&d.join("src/run.log"), false));
        assert!(!src.hides(&d.join("src/keep.log"), false));
        // `build/` is a folder rule: a file named build stays.
        assert!(!src.hides(&d.join("src/build"), false));
        let a = Rules::for_dir(&d.join("src/manifest/a"));
        assert!(a.hides(&d.join("src/manifest/a/build"), true));
        assert!(!a.hides(&d.join("src/manifest/a/ok.R"), false));
        // A nested .gitignore adds to its parents', walked down or built.
        let deep = src.child(&d.join("src/deep"));
        assert!(deep.hides(&d.join("src/deep/tmp.bin"), false) && deep.hides(&d.join("src/deep/x.log"), false));
        assert!(Rules::for_dir(&d.join("src/deep")).hides(&d.join("src/deep/tmp.bin"), false));
        let _ = std::fs::remove_dir_all(&d);

        // No .gitignore anywhere: nothing is hidden.
        let bare = std::env::temp_dir().join(format!("cove-ignore-bare-{}", std::process::id()));
        std::fs::create_dir_all(&bare).unwrap();
        assert!(!Rules::for_dir(&bare).hides(&bare.join("target"), true));
        let _ = std::fs::remove_dir_all(&bare);
    }
}
