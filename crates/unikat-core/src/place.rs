//! Where a search looks.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::names::{is_within, key};
use crate::storage::local::on_thread;

/// The id of a OneDrive account that is signed in. It names the entry in the
/// keychain and is no secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub String);

/// A folder, with everything below it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Place {
    /// On this computer, or on a drive it has mounted.
    Local { folder: PathBuf },
    /// In OneDrive, read online without the synchronized copy. The folder is
    /// its path from the top of the drive, with `/` between the names; the
    /// top itself is empty.
    OneDrive { account: AccountId, folder: String },
}

impl Place {
    pub fn is_online(&self) -> bool {
        matches!(self, Place::OneDrive { .. })
    }

    /// The same place with every link in its path followed, so that
    /// [`overlap`] sees where it really is. Fails if a local folder is not
    /// there.
    pub async fn resolved(&self) -> Result<Self> {
        match self.clone() {
            Place::Local { folder } => on_thread(move |_| Ok(Place::Local { folder: folder.canonicalize()? })).await,
            online => Ok(online),
        }
    }
}

/// A folder on this computer that the OneDrive app keeps the same as an
/// account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedFolder {
    pub folder: PathBuf,
    /// `None` if it is not certain which account it is. It could be any then.
    pub account: Option<AccountId>,
}

/// Follows the links in the paths of these folders, like [`Place::resolved`].
pub(crate) async fn resolved_synced(synced: &[SyncedFolder]) -> Result<Vec<SyncedFolder>> {
    let mut synced = synced.to_vec();
    on_thread(move |_| {
        for synced in &mut synced {
            // One that is not there any more has no files to protect.
            if let Ok(folder) = synced.folder.canonicalize() {
                synced.folder = folder;
            }
        }
        Ok(synced)
    })
    .await
}

/// How two places can be the same files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    /// They are one folder, or one lies in the other.
    Folder,
    /// One is synchronized with the other. What is deleted in one goes from
    /// the other as well, although every file seems to be there twice.
    Synced,
}

/// Whether two places are, at least in part, the same files. Both have to be
/// [`resolved`](Place::resolved), and so do the folders in `synced`.
///
/// This knows places only. That a single file is reached in two ways, such as
/// through a link, shows in its
/// [`identity`](crate::storage::Storage::identity).
pub fn overlap(source: &Place, target: &Place, synced: &[SyncedFolder]) -> Option<Overlap> {
    let nested = |one: &str, other: &str| is_within(one, other) || is_within(other, one);
    match (source, target) {
        (Place::Local { folder: one }, Place::Local { folder: other }) => {
            nested(&folder_key(one), &folder_key(other)).then_some(Overlap::Folder)
        }
        (Place::OneDrive { account: a, folder: one }, Place::OneDrive { account: b, folder: other }) => {
            let key = |folder: &str| key(folder.trim_matches('/'));
            (a == b && nested(&key(one), &key(other))).then_some(Overlap::Folder)
        }
        (Place::Local { folder }, Place::OneDrive { account, .. })
        | (Place::OneDrive { account, .. }, Place::Local { folder }) => {
            // Which online folder belongs to which local one is the OneDrive
            // app's business, so any two folders of the account count.
            let folder = folder_key(folder);
            synced
                .iter()
                .filter(|synced| synced.account.as_ref().is_none_or(|synced| synced == account))
                .any(|synced| nested(&folder, &folder_key(&synced.folder)))
                .then_some(Overlap::Synced)
        }
    }
}

/// A local folder for [`is_within`]. Paths that differ only in case count as
/// the same, which can only be too careful.
fn folder_key(folder: &Path) -> String {
    let mut text = key(&folder.to_string_lossy());
    if cfg!(windows) {
        // Resolved paths start with `\\?\`, those from a dialog do not.
        text = text.replace('\\', "/");
        text = match text.strip_prefix("//?/unc/") {
            Some(share) => format!("//{share}"),
            None => text.strip_prefix("//?/").unwrap_or(&text).to_owned(),
        };
    }
    // The root of a drive ends up empty, and everything lies below it.
    text.trim_end_matches('/').to_owned()
}

/// One of the two places that are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Source,
    Target,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Source, Side::Target];

    pub fn other(self) -> Self {
        match self {
            Side::Source => Side::Target,
            Side::Target => Side::Source,
        }
    }
}

/// What a search goes through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Finds what is in both places.
    Two { source: Place, target: Place },
    /// Finds what is in one folder more than once.
    One(Place),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved searches have to stay readable for later versions.
    #[test]
    fn places_keep_their_form_when_saved() {
        let scope = Scope::Two {
            source: Place::Local { folder: "/home/ada/Bilder".into() },
            target: Place::OneDrive { account: AccountId("a1".into()), folder: "Fotos/2024".into() },
        };
        let saved = serde_json::json!({"two": {
            "source": {"kind": "local", "folder": "/home/ada/Bilder"},
            "target": {"kind": "one_drive", "account": "a1", "folder": "Fotos/2024"},
        }});
        assert_eq!(serde_json::to_value(&scope).unwrap(), saved);
        assert_eq!(serde_json::from_value::<Scope>(saved).unwrap(), scope);
    }

    fn local(folder: &str) -> Place {
        Place::Local { folder: folder.into() }
    }

    fn online(account: &str, folder: &str) -> Place {
        Place::OneDrive { account: AccountId(account.into()), folder: folder.into() }
    }

    #[test]
    fn a_folder_overlaps_itself_and_what_is_in_it() {
        for (one, other) in [
            (local("/home/ada/Bilder"), local("/home/ada/Bilder")),
            (local("/home/ada/Bilder"), local("/home/ada/Bilder/2024")),
            (local("/home/ada/Bilder"), local("/home/ada/bilder/")),
            (local("/"), local("/home/ada")),
            (online("a", ""), online("a", "Fotos")),
            (online("a", "Fotos/2024"), online("a", "fotos")),
        ] {
            assert_eq!(overlap(&one, &other, &[]), Some(Overlap::Folder), "{one:?} {other:?}");
            assert_eq!(overlap(&other, &one, &[]), Some(Overlap::Folder), "{one:?} {other:?}");
        }
        for (one, other) in [
            (local("/home/ada/Bilder"), local("/home/ada/Bilder 2")),
            (online("a", "Fotos"), online("a", "Fotos 2")),
            (online("a", "Fotos"), online("b", "Fotos")),
            (local("/home/ada"), online("a", "")),
        ] {
            assert_eq!(overlap(&one, &other, &[]), None, "{one:?} {other:?}");
        }
    }

    #[test]
    fn a_synced_folder_overlaps_its_own_account() {
        let synced = |account: Option<&str>| {
            [SyncedFolder { folder: "/home/ada/OneDrive".into(), account: account.map(|a| AccountId(a.into())) }]
        };
        let pictures = local("/home/ada/OneDrive/Bilder");
        let own = online("a", "Fotos");
        assert_eq!(overlap(&pictures, &own, &synced(Some("a"))), Some(Overlap::Synced));
        assert_eq!(overlap(&own, &pictures, &synced(Some("a"))), Some(Overlap::Synced));
        // Around the synced folder, too.
        assert_eq!(overlap(&local("/home/ada"), &own, &synced(Some("a"))), Some(Overlap::Synced));
        // Another account holds real copies, unless it is not certain which
        // one it is.
        assert_eq!(overlap(&pictures, &own, &synced(Some("b"))), None);
        assert_eq!(overlap(&pictures, &own, &synced(None)), Some(Overlap::Synced));
        assert_eq!(overlap(&local("/home/ada/Bilder"), &own, &synced(None)), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_overlap_however_they_are_written() {
        for (one, other) in [
            (r"\\?\C:\Users\Ada\Bilder", r"c:\users\ada"),
            (r"C:\", r"C:\Users"),
            (r"\\?\UNC\nas\fotos\2024", r"\\nas\fotos"),
        ] {
            assert_eq!(overlap(&local(one), &local(other), &[]), Some(Overlap::Folder), "{one} {other}");
        }
        assert_eq!(overlap(&local(r"C:\Fotos"), &local(r"D:\Fotos"), &[]), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_to_a_folder_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Bilder")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("Bilder"), dir.path().join("Link")).unwrap();
        let place = |name: &str| Place::Local { folder: dir.path().join(name) };
        let (folder, link) = (place("Bilder").resolved().await.unwrap(), place("Link").resolved().await.unwrap());
        assert_eq!(overlap(&folder, &link, &[]), Some(Overlap::Folder));
        assert!(place("gone").resolved().await.is_err());
    }

    #[test]
    fn the_sides_are_opposites() {
        for side in Side::BOTH {
            assert_ne!(side.other(), side);
            assert_eq!(side.other().other(), side);
        }
    }
}
