//! The Files pane's explorer: new file, new folder, rename, duplicate and
//! move to trash, as any IDE has them (operator, 2026-12-11: "anywhere in
//! cove where we restrict the user in a way a normal IDE wouldnt, we should
//! improve and fix to best known standards"). It runs in the person's own
//! session, as them, so it reaches only what their account may.
//!
//! Nothing is overwritten and nothing is deleted outright: a name already
//! taken is refused, and Delete moves to the freedesktop trash in the
//! person's home (~/.local/share/Trash), where a file manager restores it.

use std::path::{Path, PathBuf};

pub fn run(op: &str, path: &Path, to: &Path, home: &Path) -> Result<PathBuf, String> {
    let show = |p: &Path| p.display().to_string();
    match op {
        "file" => {
            refuse_taken(path)?;
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", show(d)))?;
            }
            std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("{}: {e}", show(path)))?;
            Ok(path.to_owned())
        }
        "folder" => {
            refuse_taken(path)?;
            std::fs::create_dir_all(path).map_err(|e| format!("{}: {e}", show(path)))?;
            Ok(path.to_owned())
        }
        "rename" => {
            exists(path)?;
            refuse_taken(to)?;
            if to.starts_with(path) {
                return Err(format!("{} cannot go inside itself", show(path)));
            }
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", show(d)))?;
            }
            std::fs::rename(path, to).or_else(|_| copy_all(path, to).and_then(|_| remove_all(path))).map_err(|e| format!("{} to {}: {e}", show(path), show(to)))?;
            Ok(to.to_owned())
        }
        "copy" => {
            exists(path)?;
            let to = if to.as_os_str().is_empty() { free_copy_name(path) } else { to.to_owned() };
            refuse_taken(&to)?;
            if to.starts_with(path) {
                return Err(format!("{} cannot be copied inside itself", show(path)));
            }
            copy_all(path, &to).map_err(|e| format!("{}: {e}", show(&to)))?;
            Ok(to)
        }
        "trash" => trash(path, home),
        _ => Err(format!("no file operation {op}")),
    }
}

fn exists(p: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(p).is_err() {
        return Err(format!("{} is not there any more", p.display()));
    }
    Ok(())
}

fn refuse_taken(p: &Path) -> Result<(), String> {
    if p.file_name().is_none_or(|n| n.is_empty()) {
        return Err("give it a name".into());
    }
    if std::fs::symlink_metadata(p).is_ok() {
        return Err(format!("{} already exists", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    }
    Ok(())
}

/// "app.R" → "app copy.R", then "app copy 2.R", … beside it.
pub fn free_copy_name(p: &Path) -> PathBuf {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = p.is_dir();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !dir && !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let parent = p.parent().unwrap_or(Path::new("/"));
    (1..)
        .map(|n| parent.join(if n == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {n}{ext}") }))
        .find(|c| std::fs::symlink_metadata(c).is_err())
        .unwrap()
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(from)?;
    if m.file_type().is_symlink() {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(std::fs::read_link(from)?, to);
        #[cfg(not(unix))]
        return std::fs::copy(from, to).map(|_| ());
    }
    if m.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn remove_all(p: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(p)?.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }
}

/// Into ~/.local/share/Trash (the freedesktop trash spec): the file under
/// files/, and an info/<name>.trashinfo naming where it came from and when.
fn trash(p: &Path, home: &Path) -> Result<PathBuf, String> {
    exists(p)?;
    let root = home.join(".local/share/Trash");
    let (files, info) = (root.join("files"), root.join("info"));
    for d in [&files, &info] {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("nothing to trash")?;
    let to = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name}.{n}") }).find(|n| std::fs::symlink_metadata(files.join(n)).is_err() && !info.join(format!("{n}.trashinfo")).exists()).unwrap();
    let when = stamp(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64));
    std::fs::write(info.join(format!("{to}.trashinfo")), format!("[Trash Info]\nPath={}\nDeletionDate={when}\n", p.display())).map_err(|e| e.to_string())?;
    let dest = files.join(&to);
    std::fs::rename(p, &dest).or_else(|_| copy_all(p, &dest).and_then(|_| remove_all(p))).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(dest)
}

/// Seconds since 1970 as the trash spec's `YYYY-MM-DDThh:mm:ss`.
fn stamp(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cove-fileops-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn trash_dates_read_as_the_spec_says() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00");
        assert_eq!(stamp(1_709_164_800), "2024-02-29T00:00:00");
    }

    #[test]
    fn make_rename_copy_and_trash_without_overwriting() {
        let d = scratch("all");
        let home = d.join("home");
        let f = run("file", &d.join("src/r/app.R"), Path::new(""), &home).unwrap();
        assert!(f.is_file(), "a new file makes its folders");
        assert!(run("file", &f, Path::new(""), &home).unwrap_err().contains("already exists"));
        run("folder", &d.join("data"), Path::new(""), &home).unwrap();
        std::fs::write(&f, "x <- 1\n").unwrap();
        let c = run("copy", &f, Path::new(""), &home).unwrap();
        assert_eq!(c.file_name().unwrap(), "app copy.R");
        assert_eq!(run("copy", &f, Path::new(""), &home).unwrap().file_name().unwrap(), "app copy 2.R");
        let r = run("rename", &c, &d.join("data/main.R"), &home).unwrap();
        assert_eq!(std::fs::read_to_string(&r).unwrap(), "x <- 1\n");
        assert!(run("rename", &f, &r, &home).unwrap_err().contains("already exists"), "a rename never overwrites");
        assert!(run("rename", &d.join("data"), &d.join("data/inner"), &home).is_err(), "a folder cannot go inside itself");
        let t = run("trash", &d.join("data"), Path::new(""), &home).unwrap();
        assert!(!d.join("data").exists() && t.join("main.R").is_file());
        let info = std::fs::read_to_string(home.join(".local/share/Trash/info/data.trashinfo")).unwrap();
        assert!(info.contains(&format!("Path={}", d.join("data").display())));
        // A second "data" in the trash does not replace the first.
        run("folder", &d.join("data"), Path::new(""), &home).unwrap();
        assert_eq!(run("trash", &d.join("data"), Path::new(""), &home).unwrap().file_name().unwrap(), "data.2");
        let _ = std::fs::remove_dir_all(&d);
    }
}
