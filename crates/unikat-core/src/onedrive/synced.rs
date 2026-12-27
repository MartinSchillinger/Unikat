//! The folders on this computer that an app keeps the same as a OneDrive.
//!
//! What is deleted in one of them soon goes online as well, so a file that is
//! there and online is one file and not two. Too many folders here only mean
//! that Unikat deletes less, too few can cost the user a file. So what is
//! unclear counts, and what cannot be read is an error and no empty list.

use std::path::{Path, PathBuf};

use crate::names::{is_within, key};
use crate::place::SyncedFolder;
use crate::{Error, Result};

use super::{Account, AccountKind};

/// The folders on this computer that are synchronized with one of `accounts`,
/// or could be. Asks the disk, and on Windows the registry.
///
/// A folder is there once for each account it could belong to: all accounts of
/// its kind. That one account is signed in there does not rule out the others,
/// because it can have a shortcut to a folder that another one shares.
/// Microsoft allows no such shortcuts between private and business accounts.
///
/// On Linux, where Microsoft has no app, this knows the usual ones: the client
/// by abraunegg, onedriver, rclone, Insync and GNOME's online accounts. A
/// folder that another program synchronizes, or one of these from a place of
/// its own, stays unknown.
pub fn synced_folders(accounts: &[Account]) -> Result<Vec<SyncedFolder>> {
    Ok(for_accounts(system::find()?, accounts))
}

/// A folder that is synchronized.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    folder: PathBuf,
    /// `None` if it could be either.
    kind: Option<AccountKind>,
}

impl Found {
    fn new(folder: impl Into<PathBuf>, kind: Option<AccountKind>) -> Self {
        Self { folder: folder.into(), kind }
    }
}

fn for_accounts(found: Vec<Found>, accounts: &[Account]) -> Vec<SyncedFolder> {
    let mut synced = Vec::new();
    for Found { folder, kind } in &found {
        // Two sources can know the same folder, and one of them more.
        let known = found.iter().any(|other| other.kind.is_some() && lies_in(folder, &other.folder));
        let accounts: Vec<_> = match kind {
            Some(kind) => accounts.iter().filter(|account| account.kind == *kind).map(|a| Some(a.id.clone())).collect(),
            None if known => continue,
            None => vec![None],
        };
        for account in accounts {
            let folder = SyncedFolder { folder: folder.clone(), account };
            if !synced.contains(&folder) {
                synced.push(folder);
            }
        }
    }
    synced
}

fn lies_in(folder: &Path, other: &Path) -> bool {
    let key = |path: &Path| key(&path.to_string_lossy()).replace('\\', "/").trim_end_matches('/').to_owned();
    is_within(&key(folder), &key(other))
}

fn unreadable(what: &str, error: impl std::fmt::Display) -> Error {
    Error::Io(std::io::Error::other(format!("cannot see which folders OneDrive synchronizes: {what}: {error}")))
}

#[cfg(windows)]
mod system {
    use windows_registry::{CURRENT_USER, Key};

    use super::*;

    pub fn find() -> Result<Vec<Found>> {
        match open(CURRENT_USER, "Software")? {
            Some(software) => in_registry(&software),
            None => Ok(Vec::new()),
        }
    }

    /// OneDrive says in two places what it synchronizes: with its accounts,
    /// and for programs such as Office with an address for each folder.
    pub fn in_registry(software: &Key) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        for (name, account) in children(software, r"Microsoft\OneDrive\Accounts")? {
            let kind = match name.to_lowercase() {
                name if name == "personal" => Some(AccountKind::Personal),
                name if name.starts_with("business") => Some(AccountKind::Business),
                _ => None,
            };
            found.extend(text(&account, "UserFolder")?.map(|folder| Found::new(folder, kind)));
            // Libraries of SharePoint have folders of their own.
            if let Some(more) = open(&account, "ScopeIdToMountPointPathCache")? {
                for (name, value) in more.values().map_err(|error| unreadable("ScopeIdToMountPointPathCache", error))? {
                    let folder = String::try_from(value).map_err(|error| unreadable(&name, error))?;
                    found.push(Found::new(folder, kind));
                }
            }
        }
        for (_, provider) in children(software, r"SyncEngines\Providers\OneDrive")? {
            let kind = text(&provider, "UrlNamespace")?.and_then(|address| kind_of(&address));
            found.extend(text(&provider, "MountPoint")?.map(|folder| Found::new(folder, kind)));
        }
        found.retain(|found| !found.folder.as_os_str().is_empty());
        Ok(found)
    }

    /// The kind of account that has its files at an address.
    fn kind_of(address: &str) -> Option<AccountKind> {
        let address = url::Url::parse(address).ok()?; // then the kind is unknown
        let host = address.host_str()?;
        if host == "d.docs.live.net" || host == "my.microsoftpersonalcontent.com" {
            Some(AccountKind::Personal)
        } else if [".sharepoint.com", ".sharepoint.us", ".sharepoint.cn"].iter().any(|end| host.ends_with(end)) {
            Some(AccountKind::Business)
        } else {
            None
        }
    }

    /// `None` if there is no such key.
    fn open(parent: &Key, path: &str) -> Result<Option<Key>> {
        there(path, parent.open(path))
    }

    fn text(key: &Key, name: &str) -> Result<Option<String>> {
        there(name, key.get_string(name))
    }

    fn there<T>(what: &str, result: windows_registry::Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) => match std::io::Error::from(error) {
                error if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                error => Err(unreadable(what, error)),
            },
        }
    }

    fn children(parent: &Key, path: &str) -> Result<Vec<(String, Key)>> {
        let Some(key) = open(parent, path)? else { return Ok(Vec::new()) };
        let mut children = Vec::new();
        for name in key.keys().map_err(|error| unreadable(path, error))? {
            // One that goes meanwhile is not synchronized any more.
            if let Some(child) = open(&key, &name)? {
                children.push((name, child));
            }
        }
        Ok(children)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A key for one test, which is gone afterwards.
        struct Registry(String);

        impl Registry {
            fn new(name: &str) -> Self {
                Self(format!(r"Software\Unikat test {} {name}", std::process::id()))
            }

            fn key(&self, path: &str) -> Key {
                let path = format!(r"{}\{path}", self.0);
                CURRENT_USER.options().read().write().create().volatile().open(path).unwrap()
            }

            fn found(&self) -> Result<Vec<Found>> {
                in_registry(&CURRENT_USER.open(&self.0).unwrap())
            }
        }

        impl Drop for Registry {
            fn drop(&mut self) {
                CURRENT_USER.remove_tree(&self.0).unwrap();
            }
        }

        #[test]
        fn finds_the_folders_of_all_accounts() {
            let registry = Registry::new("accounts");
            let personal = registry.key(r"Microsoft\OneDrive\Accounts\Personal");
            personal.set_string("UserFolder", r"C:\Users\Ada\OneDrive").unwrap();
            let business = registry.key(r"Microsoft\OneDrive\Accounts\Business1");
            business.set_string("UserFolder", r"C:\Users\Ada\OneDrive - Firma").unwrap();
            let more = registry.key(r"Microsoft\OneDrive\Accounts\Business1\ScopeIdToMountPointPathCache");
            more.set_string("0123", r"C:\Users\Ada\Firma\Fotos - Dokumente").unwrap();
            // An account that was not set up to the end.
            registry.key(r"Microsoft\OneDrive\Accounts\Business2");
            for (name, address, folder) in [
                ("Personal", "https://d.docs.live.net/0123456789abcdef", r"C:\Users\Ada\OneDrive"),
                ("1", "https://firma.sharepoint.com/sites/a/", r"D:\Firma\A"),
                ("2", "https://somewhere.example/", r"D:\B"),
            ] {
                let provider = registry.key(&format!(r"SyncEngines\Providers\OneDrive\{name}"));
                provider.set_string("UrlNamespace", address).unwrap();
                provider.set_string("MountPoint", folder).unwrap();
            }
            let (personal, business) = (Some(AccountKind::Personal), Some(AccountKind::Business));
            let mut found = registry.found().unwrap();
            found.sort_by(|a, b| a.folder.cmp(&b.folder));
            assert_eq!(
                found,
                [
                    Found::new(r"C:\Users\Ada\Firma\Fotos - Dokumente", business),
                    Found::new(r"C:\Users\Ada\OneDrive", personal),
                    Found::new(r"C:\Users\Ada\OneDrive", personal),
                    Found::new(r"C:\Users\Ada\OneDrive - Firma", business),
                    Found::new(r"D:\B", None),
                    Found::new(r"D:\Firma\A", business),
                ]
            );
        }

        #[test]
        fn a_value_of_another_kind_is_an_error() {
            let registry = Registry::new("damaged");
            registry.key(r"Microsoft\OneDrive\Accounts\Personal").set_u32("UserFolder", 1).unwrap();
            assert!(registry.found().is_err());
        }

        #[test]
        fn without_onedrive_there_are_no_folders() {
            let registry = Registry::new("empty");
            registry.key("Microsoft");
            assert_eq!(registry.found().unwrap(), []);
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn find() -> Result<Vec<Found>> {
        match dirs::home_dir() {
            Some(home) => in_home(&home),
            None => Err(unreadable("home", "there is no home folder")),
        }
    }

    /// Since macOS 12, all folders are in one place. What the user chose
    /// instead, also on another drive, is a link to there.
    pub fn in_home(home: &Path) -> Result<Vec<Found>> {
        let cloud = home.join("Library/CloudStorage");
        let mut found = Vec::new();
        for folder in named_onedrive(&cloud)? {
            // Another name can be that of a company, or the word for
            // "Personal" in another language.
            let personal = folder.file_name().is_some_and(|name| name == "OneDrive-Personal");
            found.push(Found::new(folder, personal.then_some(AccountKind::Personal)));
        }
        // Where older versions had them. The links are in the list already.
        let old = named_onedrive(home)?.into_iter().filter(|folder| !folder.is_symlink());
        found.extend(old.map(|folder| Found::new(folder, None)));
        Ok(found)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn finds_the_folders_in_the_cloud_storage() {
            let home = tempfile::tempdir().unwrap();
            let home = home.path();
            assert_eq!(in_home(home).unwrap(), []);
            let cloud = home.join("Library/CloudStorage");
            for name in ["OneDrive-Personal", "OneDrive-Firma", "Dropbox"] {
                std::fs::create_dir_all(cloud.join(name)).unwrap();
            }
            std::os::unix::fs::symlink(cloud.join("OneDrive-Personal"), home.join("OneDrive")).unwrap();
            std::fs::create_dir(home.join("OneDrive - Alt")).unwrap();
            assert_eq!(
                in_home(home).unwrap(),
                [
                    Found::new(cloud.join("OneDrive-Firma"), None),
                    Found::new(cloud.join("OneDrive-Personal"), Some(AccountKind::Personal)),
                    Found::new(home.join("OneDrive - Alt"), None),
                ]
            );
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::ffi::OsString;
    use std::fs;
    use std::io::ErrorKind;
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    pub fn find() -> Result<Vec<Found>> {
        let (Some(home), Some(config)) = (dirs::home_dir(), dirs::config_dir()) else {
            return Err(unreadable("home", "there is no home folder"));
        };
        let mounts = fs::read("/proc/self/mountinfo").map_err(|error| unreadable("/proc/self/mountinfo", error))?;
        let folders = [
            named_onedrive(&home)?,
            insync(&home).into_iter().collect(),
            configured(&home, &config, Path::new("/etc/onedrive/config"))?,
            mounted(&mounts)?,
        ];
        // None of them says which kind of account it has.
        Ok(folders.into_iter().flatten().map(|folder| Found::new(folder, None)).collect())
    }

    /// Where Insync has its folders, unless the user chose another place.
    fn insync(home: &Path) -> Option<PathBuf> {
        Some(home.join("Insync")).filter(|folder| folder.is_dir())
    }

    /// The folders of the client by abraunegg. Its own folder is
    /// `~/OneDrive`; its settings can name another one. For several accounts
    /// there are several folders with settings, each with the file
    /// `refresh_token` of its account.
    pub fn configured(home: &Path, config: &Path, for_all: &Path) -> Result<Vec<PathBuf>> {
        let mut files = vec![for_all.to_owned()];
        for folder in entries(config)? {
            // One that does not let Unikat in is no folder of this user.
            if folder.file_name().is_some_and(|name| name == "onedrive") || folder.join("refresh_token").is_file() {
                files.push(folder.join("config"));
            }
        }
        let mut folders = Vec::new();
        for file in files {
            let text = match fs::read_to_string(&file) {
                Ok(text) => text,
                Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => continue,
                Err(error) => return Err(unreadable(&file.to_string_lossy(), error)),
            };
            for line in text.lines() {
                let Some((name, value)) = line.split_once('=') else { continue };
                if name.trim() != "sync_dir" {
                    continue;
                }
                let value = value.trim().trim_matches('"');
                let folder = match value.strip_prefix('~') {
                    Some(rest) => home.join(rest.trim_start_matches('/')),
                    None => PathBuf::from(value),
                };
                if !folder.is_absolute() {
                    return Err(unreadable(&file.to_string_lossy(), "sync_dir is no full path"));
                }
                folders.push(folder);
            }
        }
        Ok(folders)
    }

    /// The folders that a program shows as a drive, from the list of mounts.
    /// Each line has fields with a space between them: the fifth is the
    /// folder, and after a `-` come the kind of drive and its source.
    pub fn mounted(mounts: &[u8]) -> Result<Vec<PathBuf>> {
        let mut folders = Vec::new();
        for line in mounts.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            let fields: Vec<_> = line.split(|byte| *byte == b' ').collect();
            let end = fields.iter().position(|field| *field == b"-");
            let (Some(folder), Some(end)) = (fields.get(4), end) else {
                return Err(unreadable("/proc/self/mountinfo", "a line has another form"));
            };
            let field =
                |index: usize| fields.get(end + index).map(|field| String::from_utf8_lossy(field).to_lowercase());
            let (kind, source) = (field(1).unwrap_or_default(), field(2).unwrap_or_default());
            if !kind.starts_with("fuse") {
                continue;
            }
            let folder = PathBuf::from(OsString::from_vec(unescape(folder)));
            if kind == "fuse.gvfsd-fuse" {
                // GNOME has all its online places in this one. The list also
                // has those of other users, which Unikat cannot search.
                match fs::read_dir(&folder) {
                    Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
                    _ => folders.extend(named_onedrive(&folder)?),
                }
            } else if kind == "fuse.rclone" || kind.contains("onedrive") || source.contains("onedrive") {
                // For rclone, the source only has the name the user gave it.
                folders.push(folder);
            }
        }
        Ok(folders)
    }

    /// Spaces and the like are written as `\040`.
    fn unescape(field: &[u8]) -> Vec<u8> {
        let mut text = Vec::with_capacity(field.len());
        let mut rest = field;
        while let Some((first, after)) = rest.split_first() {
            let code = after.get(..3).filter(|_| *first == b'\\').and_then(|digits| std::str::from_utf8(digits).ok());
            match code.and_then(|digits| u8::from_str_radix(digits, 8).ok()) {
                Some(byte) => {
                    text.push(byte);
                    rest = &after[3..];
                }
                None => {
                    text.push(*first);
                    rest = after;
                }
            }
        }
        text
    }

    #[cfg(test)]
    mod tests {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        fn write(file: PathBuf, text: &str) {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        #[test]
        fn finds_the_folders_in_settings() {
            let dir = tempfile::tempdir().unwrap();
            let (home, config, for_all) = (Path::new("/home/ada"), dir.path().join("config"), dir.path().join("all"));
            assert!(configured(home, &config, &for_all).unwrap().is_empty());
            write(for_all.clone(), "sync_dir = \"/srv/onedrive\"\n");
            write(
                config.join("onedrive/config"),
                "# sync_dir = \"~/no\"\nskip_dir = \"x\"\nsync_dir = \"~/Meine Cloud\"\n",
            );
            write(config.join("firma/config"), "sync_dir=\"/data/Firma\"");
            write(config.join("firma/refresh_token"), "");
            write(config.join("other/config"), "sync_dir = \"/data/other\"");
            let mut folders = configured(home, &config, &for_all).unwrap();
            folders.sort();
            assert_eq!(folders, ["/data/Firma", "/home/ada/Meine Cloud", "/srv/onedrive"].map(PathBuf::from));
        }

        #[test]
        fn settings_that_are_not_understood_are_an_error() {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("onedrive/config");
            write(file.clone(), "sync_dir = \"Cloud\"");
            assert!(configured(Path::new("/home/ada"), dir.path(), Path::new("/no/such/file")).is_err());
            fs::write(&file, [b's', 0xff]).unwrap();
            assert!(configured(Path::new("/home/ada"), dir.path(), Path::new("/no/such/file")).is_err());
        }

        #[test]
        fn a_folder_that_cannot_be_read_is_an_error() {
            let dir = tempfile::tempdir().unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o000)).unwrap();
            // The administrator can read it all the same.
            if fs::read_dir(dir.path()).is_err() {
                assert!(named_onedrive(dir.path()).is_err());
            }
            let file = tempfile::NamedTempFile::new().unwrap();
            assert!(named_onedrive(file.path()).is_err());
        }

        #[test]
        fn finds_the_folders_that_are_mounted() {
            let gvfs = tempfile::tempdir().unwrap();
            for name in ["onedrive:host=example.org,user=ada", "smb-share:server=nas,share=a"] {
                fs::create_dir(gvfs.path().join(name)).unwrap();
            }
            let mounts = format!(
                "22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n\
                 50 22 0:44 / /home/ada/Meine\\040Cloud rw,nosuid - fuse.onedriver onedriver rw\n\
                 51 22 0:45 / /mnt/cloud rw,nosuid shared:3 master:2 - fuse.rclone privat: rw\n\
                 52 22 0:46 / /mnt/server rw - fuse.sshfs ada@example.org: rw\n\
                 53 22 0:47 / {} rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
                gvfs.path().display()
            );
            assert_eq!(
                mounted(mounts.as_bytes()).unwrap(),
                [
                    "/home/ada/Meine Cloud".into(),
                    "/mnt/cloud".into(),
                    gvfs.path().join("onedrive:host=example.org,user=ada")
                ]
            );
            assert!(mounted(b"something else").is_err());
        }
    }
}

/// The folders whose name starts with "OneDrive", in a folder that need not
/// be there. One that cannot be looked at is among them.
#[cfg(not(windows))]
fn named_onedrive(parent: &Path) -> Result<Vec<PathBuf>> {
    let is_onedrive = |path: &PathBuf| {
        path.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("onedrive"))
    };
    Ok(entries(parent)?.into_iter().filter(|path| is_onedrive(path) && !path.is_file()).collect())
}

/// What is in a folder, sorted. Nothing if there is no such folder.
#[cfg(not(windows))]
fn entries(folder: &Path) -> Result<Vec<PathBuf>> {
    let failed = |error| unreadable(&folder.to_string_lossy(), error);
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        paths.push(entry.map_err(failed)?.path());
    }
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::AccountId;

    fn account(id: &str, kind: AccountKind) -> Account {
        Account { id: AccountId(id.into()), kind, email: format!("{id}@example.org"), shared_access: false }
    }

    #[test]
    fn a_folder_counts_for_every_account_it_could_belong_to() {
        let (personal, business) = (Some(AccountKind::Personal), Some(AccountKind::Business));
        let accounts = [
            account("p1", AccountKind::Personal),
            account("p2", AccountKind::Personal),
            account("b", AccountKind::Business),
        ];
        let found = vec![
            Found::new("/OneDrive", personal),
            Found::new("/OneDrive", personal),
            Found::new("/Firma", business),
            Found::new("/Cloud", None),
        ];
        let synced = for_accounts(found.clone(), &accounts);
        let synced: Vec<_> = synced
            .iter()
            .map(|synced| (synced.folder.to_str().unwrap(), synced.account.as_ref().map(|id| id.0.as_str())))
            .collect();
        let expected = [("/OneDrive", Some("p1")), ("/OneDrive", Some("p2")), ("/Firma", Some("b")), ("/Cloud", None)];
        assert_eq!(synced, expected);
        // With nobody signed in, nothing online is compared.
        assert_eq!(for_accounts(found, &[]).len(), 1);
    }

    /// One source may not say the kind of a folder that another one knows.
    #[test]
    fn what_is_known_of_a_folder_counts() {
        let accounts = [account("p", AccountKind::Personal), account("b", AccountKind::Business)];
        let found = vec![
            Found::new(r"c:\users\ada\onedrive\Geteilt", None),
            Found::new(r"C:\Users\Ada\OneDrive\", Some(AccountKind::Personal)),
            Found::new(r"C:\Users\Ada\OneDrive 2", None),
        ];
        let synced = for_accounts(found, &accounts);
        assert_eq!(
            synced.iter().map(|synced| synced.account.clone()).collect::<Vec<_>>(),
            [Some(AccountId("p".into())), None]
        );
    }

    /// Whatever this computer has, looking must not fail.
    #[test]
    fn this_computer_can_be_asked() {
        synced_folders(&[]).unwrap();
    }
}
