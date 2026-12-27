//! The trash of this computer. A file that it does not take stays where it
//! is.

#[cfg(all(unix, not(target_os = "macos")))]
#[path = "trash/freedesktop.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "trash/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "trash/windows.rs"]
mod system;

use std::io;
use std::path::Path;

pub(super) use system::Trash;

/// Why a file is not in the trash.
#[derive(Debug)]
pub(super) enum Refused {
    /// There is no trash for it, or it does not fit in it.
    NoTrash,
    Failed(io::Error),
}

/// Whether a folder holds deleted files: the trash of this computer, or that
/// of a network drive.
pub(super) fn is_trash(name: &str, path: &Path) -> bool {
    const NAMES: [&str; 6] = ["$RECYCLE.BIN", ".Trash", ".Trashes", "#recycle", "@Recycle", ".recycle"];
    NAMES.iter().any(|trash| trash.eq_ignore_ascii_case(name))
        || name.strip_prefix(".Trash-").is_some_and(|user| user.bytes().all(|byte| byte.is_ascii_digit()))
        || (cfg!(target_os = "linux")
            && name == "Trash"
            && dirs::data_dir().is_some_and(|data| data.join(name) == path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_folders_of_deleted_files() {
        for name in ["$Recycle.Bin", ".Trash-1000", ".Trashes", "#recycle"] {
            assert!(is_trash(name, Path::new("/mnt").join(name).as_path()), "{name}");
        }
        for name in ["Trash", ".Trash-alt", "Recycle", "Papierkorb"] {
            assert!(!is_trash(name, Path::new("/mnt").join(name).as_path()), "{name}");
        }
    }
}
