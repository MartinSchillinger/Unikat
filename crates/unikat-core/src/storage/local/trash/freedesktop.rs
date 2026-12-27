//! The trash of Linux desktops, as described at
//! <https://specifications.freedesktop.org/trash-spec/latest/>.
//!
//! A file goes to the trash in the home folder if that is on the same drive,
//! and otherwise to the one at the top of its own drive. It is only ever
//! renamed and never copied to another drive, like other file managers do it.

use std::fmt::Write as _;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::Refused;

/// The longest file name that Linux takes.
const LONGEST_NAME: usize = 255;

#[derive(Debug)]
pub(in super::super) struct Trash {
    home: Option<PathBuf>,
}

/// A trash folder that may be there or not.
struct Candidate {
    folder: PathBuf,
    /// The top of the drive, unless this is the trash in the home folder.
    top: Option<PathBuf>,
}

impl Trash {
    pub(in super::super) fn new() -> Self {
        Self { home: dirs::data_dir().map(|data| data.join("Trash")) }
    }

    #[cfg(test)]
    pub(in super::super) fn at(home: PathBuf) -> Self {
        Self { home: Some(home) }
    }

    /// Whether files in this folder can probably go to a trash.
    pub(in super::super) fn exists_for(&self, folder: &Path) -> bool {
        self.candidates(folder).unwrap_or_default().iter().any(|candidate| {
            let there = candidate.folder.ancestors().find(|folder| folder.exists());
            there.is_some_and(|there| rustix::fs::access(there, rustix::fs::Access::WRITE_OK).is_ok())
        })
    }

    /// Moves the file to the trash.
    pub(in super::super) fn take(&self, path: &Path) -> Result<(), Refused> {
        let parent = path.parent().ok_or_else(|| Refused::Failed(ErrorKind::InvalidInput.into()))?;
        for candidate in self.candidates(parent).map_err(Refused::Failed)? {
            match candidate.take(path) {
                Err(Refused::NoTrash) => {}
                done => return done,
            }
        }
        Err(Refused::NoTrash)
    }

    /// The trash folders for the files of a folder, the best one first.
    fn candidates(&self, folder: &Path) -> io::Result<Vec<Candidate>> {
        let drive = fs::metadata(folder)?.dev();
        let is_here = |folder: &Path| fs::metadata(folder).is_ok_and(|there| there.dev() == drive);
        let mut candidates = Vec::new();
        if let Some(home) = &self.home
            && home.ancestors().find(|folder| folder.exists()).is_some_and(is_here)
        {
            candidates.push(Candidate { folder: home.clone(), top: None });
        }
        let top = folder.ancestors().take_while(|folder| is_here(folder)).last().unwrap_or(folder);
        let user = rustix::process::getuid().as_raw();
        let shared = top.join(".Trash");
        // The administrator can set up one for everybody. If it is a link or
        // lacks the sticky bit, others could take the files out of it.
        if fs::symlink_metadata(&shared).is_ok_and(|it| it.is_dir() && it.permissions().mode() & 0o1000 != 0) {
            candidates.push(Candidate { folder: shared.join(user.to_string()), top: Some(top.to_owned()) });
        }
        candidates.push(Candidate { folder: top.join(format!(".Trash-{user}")), top: Some(top.to_owned()) });
        Ok(candidates)
    }
}

impl Candidate {
    fn take(&self, path: &Path) -> Result<(), Refused> {
        let (files, info) = (self.folder.join("files"), self.folder.join("info"));
        // A link in place of the trash could lead anywhere.
        if self.top.is_some() && fs::symlink_metadata(&self.folder).is_ok_and(|it| it.is_symlink()) {
            return Err(Refused::NoTrash);
        }
        for folder in [&files, &info] {
            DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(no_room)?;
        }
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.ok_or_else(|| Refused::Failed(ErrorKind::InvalidInput.into()))?;
        let note = self.note(path);
        for number in 1u32.. {
            let name = name_in_trash(name, number);
            let (file, info) = (files.join(&name), info.join(format!("{name}.trashinfo")));
            // Creating both reserves the name, so that nothing in the trash
            // is overwritten. The note comes first: without it, nobody would
            // know where the file came from.
            if !create(&info, note.as_bytes()).map_err(no_room)? {
                continue;
            }
            let moved = match create(&file, b"") {
                Ok(true) => fs::rename(path, &file).map_err(|error| {
                    remove_own(&file);
                    if error.kind() == ErrorKind::CrossesDevices { Refused::NoTrash } else { Refused::Failed(error) }
                }),
                Ok(false) => {
                    remove_own(&info);
                    continue;
                }
                Err(error) => Err(no_room(error)),
            };
            if moved.is_err() {
                remove_own(&info);
            }
            return moved;
        }
        Err(Refused::NoTrash)
    }

    /// Says where the file came from, for putting it back.
    fn note(&self, path: &Path) -> String {
        let path = self.top.as_ref().and_then(|top| path.strip_prefix(top).ok()).unwrap_or(path);
        let mut encoded = String::new();
        for byte in path.as_os_str().as_encoded_bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~/".contains(byte) {
                encoded.push(char::from(*byte));
            } else {
                write!(encoded, "%{byte:02X}").expect("a string takes everything");
            }
        }
        format!(
            "[Trash Info]\nPath={encoded}\nDeletionDate={}\n",
            jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S")
        )
    }
}

/// Another name for each number, short enough for `.trashinfo` after it.
fn name_in_trash(name: &str, number: u32) -> String {
    let number = if number == 1 { String::new() } else { format!(".{number}") };
    let room = LONGEST_NAME - ".trashinfo".len() - number.len();
    format!("{}{number}", &name[..name.floor_char_boundary(room)])
}

/// Creates a file with this content; `false` if there is one already.
fn create(path: &Path, content: &[u8]) -> io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            if let Err(error) = file.write_all(content) {
                remove_own(path);
                return Err(error);
            }
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes a file that was only created to reserve its name.
fn remove_own(path: &Path) {
    // If it stays, the trash shows an empty file, and nothing is lost.
    let _ = fs::remove_file(path);
}

/// The trash itself could not be written to.
fn no_room(error: io::Error) -> Refused {
    match error.kind() {
        ErrorKind::PermissionDenied
        | ErrorKind::ReadOnlyFilesystem
        | ErrorKind::StorageFull
        | ErrorKind::QuotaExceeded
        | ErrorKind::NotADirectory
        | ErrorKind::AlreadyExists
        | ErrorKind::Unsupported => Refused::NoTrash,
        _ => Refused::Failed(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Setup {
        _folder: tempfile::TempDir,
        root: PathBuf,
        trash: Trash,
    }

    fn setup() -> Setup {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let trash = Trash::at(root.join("home/Trash"));
        Setup { _folder: folder, root, trash }
    }

    #[test]
    fn a_file_goes_to_the_trash_with_a_note_of_its_origin() {
        let Setup { root, trash, .. } = &setup();
        let file = root.join("Früh ling%.jpg");
        fs::write(&file, "photo").unwrap();
        trash.take(&file).unwrap();
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(root.join("home/Trash/files/Früh ling%.jpg")).unwrap(), "photo");
        let note = fs::read_to_string(root.join("home/Trash/info/Früh ling%.jpg.trashinfo")).unwrap();
        let lines: Vec<_> = note.lines().collect();
        assert_eq!(lines[0], "[Trash Info]");
        assert_eq!(lines[1], format!("Path={}/Fr%C3%BCh%20ling%25.jpg", root.display()));
        let date = lines[2].strip_prefix("DeletionDate=").unwrap();
        date.parse::<jiff::civil::DateTime>().unwrap();
        assert_eq!(date.len(), "2026-12-27T15:00:00".len());
        assert_eq!(fs::metadata(root.join("home/Trash")).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn nothing_in_the_trash_is_overwritten() {
        let Setup { root, trash, .. } = &setup();
        for content in ["one", "two", "three"] {
            fs::write(root.join("a.jpg"), content).unwrap();
            trash.take(&root.join("a.jpg")).unwrap();
        }
        // Left by another program, without a note.
        fs::write(root.join("home/Trash/files/b.jpg"), "old").unwrap();
        fs::write(root.join("b.jpg"), "new").unwrap();
        trash.take(&root.join("b.jpg")).unwrap();
        let files = root.join("home/Trash/files");
        for (name, content) in
            [("a.jpg", "one"), ("a.jpg.2", "two"), ("a.jpg.3", "three"), ("b.jpg", "old"), ("b.jpg.2", "new")]
        {
            assert_eq!(fs::read_to_string(files.join(name)).unwrap(), content, "{name}");
        }
        assert_eq!(fs::read_dir(root.join("home/Trash/info")).unwrap().count(), 4);
    }

    #[test]
    fn long_names_fit() {
        let Setup { root, trash, .. } = &setup();
        let name = "ü".repeat(127);
        for _ in 0..2 {
            fs::write(root.join(&name), "").unwrap();
            trash.take(&root.join(&name)).unwrap();
        }
        assert_eq!(fs::read_dir(root.join("home/Trash/files")).unwrap().count(), 2);
    }

    #[test]
    fn a_failed_move_leaves_the_file_and_no_traces() {
        let Setup { root, trash, .. } = &setup();
        assert!(matches!(trash.take(&root.join("gone.jpg")), Err(Refused::Failed(_))));
        for folder in ["files", "info"] {
            assert_eq!(fs::read_dir(root.join("home/Trash").join(folder)).unwrap().count(), 0, "{folder}");
        }
    }

    /// `/dev/shm` is a drive of its own nearly everywhere. Its top belongs to
    /// the administrator, but everybody may create files there.
    #[test]
    fn a_file_on_another_drive_stays_on_it() {
        let Setup { root, trash, .. } = &setup();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else { return };
        if fs::metadata(other.path()).unwrap().dev() == fs::metadata(root).unwrap().dev() {
            return;
        }
        // The top of the drive here is the test's own folder.
        let candidate = Candidate { folder: other.path().join(".Trash-7"), top: Some(other.path().to_owned()) };
        let file = other.path().join("2024/a.jpg");
        fs::create_dir(other.path().join("2024")).unwrap();
        fs::write(&file, "photo").unwrap();
        // The trash in the home folder is on another drive, so it is no
        // candidate, and it would refuse the file too.
        assert!(trash.candidates(other.path()).unwrap().iter().all(|candidate| candidate.top.is_some()));
        let home = Candidate { folder: root.join("home/Trash"), top: None };
        assert!(matches!(home.take(&file), Err(Refused::NoTrash)));
        assert_eq!(fs::read_to_string(&file).unwrap(), "photo");
        assert_eq!(fs::read_dir(root.join("home/Trash/files")).unwrap().count(), 0);

        candidate.take(&file).unwrap();
        assert!(!file.exists());
        let note = fs::read_to_string(other.path().join(".Trash-7/info/a.jpg.trashinfo")).unwrap();
        assert!(note.contains("\nPath=2024/a.jpg\n"), "{note}");
    }

    #[test]
    fn a_link_is_no_trash() {
        let Setup { root, .. } = &setup();
        fs::create_dir(root.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), root.join(".Trash-7")).unwrap();
        fs::write(root.join("a.jpg"), "photo").unwrap();
        let candidate = Candidate { folder: root.join(".Trash-7"), top: Some(root.clone()) };
        assert!(matches!(candidate.take(&root.join("a.jpg")), Err(Refused::NoTrash)));
        assert!(root.join("a.jpg").exists());
        assert_eq!(fs::read_dir(root.join("elsewhere")).unwrap().count(), 0);
    }

    #[test]
    fn without_a_place_for_a_trash_the_file_stays() {
        let Setup { root, .. } = &setup();
        // A file where the trash would be, which stops the administrator too.
        fs::write(root.join("home"), "").unwrap();
        fs::write(root.join("a.jpg"), "photo").unwrap();
        let candidate = Candidate { folder: root.join("home/Trash"), top: None };
        assert!(matches!(candidate.take(&root.join("a.jpg")), Err(Refused::NoTrash)));
        assert!(root.join("a.jpg").exists());
    }
}
