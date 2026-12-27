//! The recycle bin.
//!
//! The usual ways to it delete a file for good if the bin does not take it:
//! on a network drive without a word, and one that is too large after a
//! question that Unikat cannot see. The crate `trash` asks for recycling and
//! nothing else, and gets an error instead.

use std::io;
use std::path::{Component, Path, Prefix};

use super::Refused;

#[derive(Debug)]
pub(in super::super) struct Trash;

impl Trash {
    pub(in super::super) fn new() -> Self {
        Self
    }

    /// Whether files in this folder can probably go to the recycle bin.
    /// Network drives have none, also with a letter of their own, since the
    /// path is resolved. Most memory sticks have none either, which only
    /// shows when a file is refused.
    pub(in super::super) fn exists_for(&self, folder: &Path) -> bool {
        !matches!(
            folder.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        )
    }

    /// Moves the file to the recycle bin.
    pub(in super::super) fn take(&self, path: &Path) -> Result<(), Refused> {
        trash::delete(path).map_err(|error| match error {
            trash::Error::Os { code, .. } if refuses(code) => Refused::NoTrash,
            error => Refused::Failed(io::Error::other(error)),
        })
    }
}

/// Whether the error means that the bin does not take the file: it is
/// unavailable (0x80270035, 0x8027003a), turned off (…36), or too small for
/// the file (…37) or its path (…38). The names are `COPYENGINE_E_RECYCLE_*`.
fn refuses(code: i32) -> bool {
    matches!(code as u32, 0x8027_0035..=0x8027_0038 | 0x8027_003a)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn network_drives_have_no_recycle_bin() {
        assert!(Trash.exists_for(Path::new(r"\\?\C:\Bilder")));
        assert!(!Trash.exists_for(Path::new(r"\\?\UNC\nas\Bilder")));
        assert!(!Trash.exists_for(Path::new(r"\\nas\Bilder")));
    }

    #[test]
    #[ignore = "uses the recycle bin of the user"]
    fn real_trash_takes_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let name = format!("unikat-test-{}.jpg", std::process::id());
        let file = folder.path().canonicalize().unwrap().join(&name);
        fs::write(&file, "photo").unwrap();
        Trash.take(&file).unwrap();
        assert!(!file.exists());
        let mut items = trash::os_limited::list().unwrap();
        items.retain(|item| item.name.to_string_lossy() == name);
        assert_eq!(items.len(), 1, "the file is not in the recycle bin");
        trash::os_limited::restore_all(items).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "photo");
    }

    /// The share that Windows has for every drive, for administrators.
    #[test]
    #[ignore = "needs an administrator"]
    fn real_trash_leaves_a_file_on_a_network_drive() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.jpg"), "photo").unwrap();
        let local = folder.path().canonicalize().unwrap();
        let (drive, rest) = local.to_str().unwrap().trim_start_matches(r"\\?\").split_once(r":\").unwrap();
        let share = Path::new(&format!(r"\\localhost\{drive}$\{rest}")).canonicalize().unwrap();
        assert!(!Trash.exists_for(&share), "{share:?}");
        let refused = Trash.take(&share.join("a.jpg"));
        assert_eq!(fs::read_to_string(folder.path().join("a.jpg")).unwrap(), "photo");
        assert!(matches!(refused, Err(Refused::NoTrash)), "{refused:?}");
    }
}
