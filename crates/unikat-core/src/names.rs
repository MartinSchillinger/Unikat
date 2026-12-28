//! Paths and names across systems.
//!
//! The same folder can be written differently in two places: macOS may take an
//! umlaut apart into a letter and its dots, and Windows, macOS and OneDrive do
//! not care about upper and lower case. All paths here are like
//! [`FileEntry::path`](crate::storage::FileEntry::path).

use unicode_normalization::UnicodeNormalization;

/// A form of a path or name that is the same for every way to write it. Only
/// for comparing: it may not be how any system knows the file.
pub fn key(path: &str) -> String {
    path.nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// The folder a file or folder is in. The top of the place is empty, and so is
/// what it is in.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The name without the folders in front.
pub fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// A path below a folder, which can be the top.
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// The same path with a number, for when the name is taken: `a.jpg` becomes
/// `a (2).jpg`. The number 1 is the path as it is.
pub fn numbered(path: &str, number: usize) -> String {
    if number < 2 {
        return path.to_owned();
    }
    let start = path.len() - name(path).len();
    match name(path).rsplit_once('.') {
        // A name such as `.profile` has no ending.
        Some((stem, ending)) if !stem.is_empty() => format!("{}{stem} ({number}).{ending}", &path[..start]),
        _ => format!("{path} ({number})"),
    }
}

/// Whether `path` is `folder` or lies below it, both as [`key`]s. Everything
/// lies below the top, which is empty.
pub fn is_within(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Folders with everything below them, such as
/// [`RuleSet::excluded`](crate::rules::RuleSet::excluded).
#[derive(Debug, Clone, Default)]
pub struct Folders(Vec<String>);

impl Folders {
    pub fn new<T: AsRef<str>>(folders: &[T]) -> Self {
        Self(folders.iter().map(|folder| key(folder.as_ref().trim_matches('/'))).collect())
    }

    /// Whether the file or folder is one of these folders or lies below one.
    pub fn contain(&self, path: &str) -> bool {
        // Most rule sets name no folder, and there can be many files.
        !self.0.is_empty() && {
            let path = key(path);
            self.0.iter().any(|folder| is_within(&path, folder))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_one_key_however_it_is_written() {
        let composed = "Bilder/Fr\u{fc}hling";
        assert_eq!(key(composed), key("Bilder/Fru\u{308}hling"));
        assert_eq!(key(composed), key("BILDER/FR\u{dc}HLING"));
        assert_ne!(key(composed), key("Bilder/Fruhling"));
    }

    #[test]
    fn a_path_is_split_at_the_last_folder() {
        assert_eq!((parent("2024/Harz/a.jpg"), name("2024/Harz/a.jpg")), ("2024/Harz", "a.jpg"));
        assert_eq!((parent("a.jpg"), name("a.jpg")), ("", "a.jpg"));
    }

    #[test]
    fn a_number_goes_in_front_of_the_ending() {
        for (path, second) in [
            ("2024/a.b.jpg", "2024/a.b (2).jpg"),
            ("a.jpg", "a (2).jpg"),
            ("v1.0/README", "v1.0/README (2)"),
            ("x/.profile", "x/.profile (2)"),
        ] {
            assert_eq!((numbered(path, 1).as_str(), numbered(path, 2).as_str()), (path, second));
        }
        assert_eq!((join("", "a"), join("x/y", "a")), ("a".into(), "x/y/a".into()));
    }

    #[test]
    fn folders_contain_what_is_below_them_and_nothing_else() {
        let folders = Folders::new(&["Bilder/Fru\u{308}hling", "/tmp/"]);
        for path in ["Bilder/Fr\u{fc}hling", "bilder/fr\u{fc}hling/a.jpg", "tmp/x/y.jpg"] {
            assert!(folders.contain(path), "{path}");
        }
        for path in ["Bilder/Fr\u{fc}hling 2/a.jpg", "Bilder/a.jpg", "Bilder", "x/tmp/y.jpg", ""] {
            assert!(!folders.contain(path), "{path}");
        }
        assert!(!Folders::default().contain("a.jpg"));
        // Leaving out the top leaves out everything, and deletes nothing.
        assert!(Folders::new(&[""]).contain("a.jpg"));
    }
}
