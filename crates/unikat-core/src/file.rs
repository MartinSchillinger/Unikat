//! Writing Unikat's own files, and lists that the user saves. Never for the
//! files that Unikat finds, which only a [`Storage`](crate::storage::Storage)
//! may change.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Replaces a file as a whole: whatever happens meanwhile, the path has
/// either the old content or all of the new one.
pub fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    // Where the user put a link, the file it points to is replaced.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let mut part = path.clone().into_os_string();
    part.push(format!(".{}.part", std::process::id()));
    let part = PathBuf::from(part);
    let written = std::fs::File::create(&part)
        .and_then(|mut file| file.write_all(content).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&part, &path));
    if written.is_err() {
        std::fs::remove_file(&part).ok(); // the error that matters is the first one
    }
    written
}

/// Gives a damaged file another name, one that is not taken, and returns it:
/// `settings.json` becomes `settings.damaged.json`.
pub fn move_aside(path: &Path) -> io::Result<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let free = (1..)
        .map(|n| {
            let number = if n == 1 { String::new() } else { format!("-{n}") };
            path.with_file_name(format!("{stem}.damaged{number}{extension}"))
        })
        .find(|candidate| !candidate.exists())
        .expect("some number is free");
    std::fs::rename(path, &free)?;
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_keeps_the_old_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        replace(&path, b"old").unwrap();
        // The new file cannot be written: a folder has its name.
        let part = dir.path().join(format!("settings.json.{}.part", std::process::id()));
        std::fs::create_dir(&part).unwrap();
        assert!(replace(&path, b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn a_damaged_file_never_takes_the_name_of_another() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rule_sets.json");
        for name in ["rule_sets.damaged.json", "rule_sets.damaged-2.json"] {
            std::fs::write(&path, name).unwrap();
            assert_eq!(move_aside(&path).unwrap(), dir.path().join(name));
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("rule_sets.damaged.json")).unwrap(),
            "rule_sets.damaged.json"
        );
    }
}
