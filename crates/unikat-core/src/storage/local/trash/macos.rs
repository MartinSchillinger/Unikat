//! The trash of macOS.

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask, NSString, NSURL};

use super::Refused;

#[derive(Debug)]
pub(in super::super) struct Trash;

impl Trash {
    pub(in super::super) fn new() -> Self {
        Self
    }

    /// Whether files in this folder can probably go to a trash.
    pub(in super::super) fn exists_for(&self, folder: &Path) -> bool {
        autoreleasepool(|_| url(folder).is_some_and(|url| has_trash(&url)))
    }

    /// Moves the file to the trash.
    pub(in super::super) fn take(&self, path: &Path) -> Result<(), Refused> {
        self.take_to(path).map(|_| ())
    }

    /// Returns where the file is now, as far as the system says it.
    fn take_to(&self, path: &Path) -> Result<Option<PathBuf>, Refused> {
        autoreleasepool(|_| {
            let url = url(path).ok_or_else(|| Refused::Failed(io::ErrorKind::InvalidInput.into()))?;
            let mut there = None;
            match NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, Some(&mut there)) {
                Ok(()) => Ok(there.and_then(|url| url.path()).map(|path| path.to_string().into())),
                // It never deletes for good. How it says that there is no
                // trash depends on the drive, so look for one.
                Err(_) if !has_trash(&url) => Err(Refused::NoTrash),
                Err(error) => Err(Refused::Failed(io::Error::other(error.localizedDescription().to_string()))),
            }
        })
    }
}

fn url(path: &Path) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?)))
}

fn has_trash(url: &NSURL) -> bool {
    NSFileManager::defaultManager()
        .URLForDirectory_inDomain_appropriateForURL_create_error(
            NSSearchPathDirectory::TrashDirectory,
            NSSearchPathDomainMask::UserDomainMask,
            Some(url),
            false,
        )
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    #[ignore = "uses the trash of the user"]
    fn real_trash_takes_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().canonicalize().unwrap().join(format!("unikat-tést-{}.jpg", std::process::id()));
        fs::write(&file, "photo").unwrap();
        assert!(Trash.exists_for(folder.path()));
        let there = Trash.take_to(&file).unwrap().expect("the system says where the file is");
        assert!(!file.exists());
        assert!(there.components().any(|part| part.as_os_str() == ".Trash"), "{there:?}");
        assert_eq!(fs::read_to_string(&there).unwrap(), "photo");
        fs::remove_file(there).unwrap();
    }
}
