//! Where a search looks.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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

/// A folder on this computer that the OneDrive app keeps the same as an
/// account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedFolder {
    pub folder: PathBuf,
    /// `None` if it is not certain which account it is. It could be any then.
    pub account: Option<AccountId>,
}

/// One of the two places that are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

    #[test]
    fn the_sides_are_opposites() {
        for side in Side::BOTH {
            assert_ne!(side.other(), side);
            assert_eq!(side.other().other(), side);
        }
    }
}
