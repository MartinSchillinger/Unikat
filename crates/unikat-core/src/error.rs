use thiserror::Error;

/// Errors produced by the Unikat core.
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    /// The file is not the one that was found any more. It was left alone.
    #[error("{0} was changed since it was found")]
    Changed(String),

    /// The file is not there any more.
    #[error("{0} is gone")]
    Gone(String),

    /// The place has no trash, or this file does not fit in it. It was left
    /// alone; only the user can decide to delete it for good.
    #[error("{0} cannot go to a trash")]
    NoTrash(String),

    /// The drive a folder was on is not there any more, although the folder is.
    #[error("the drive went away")]
    Away,

    /// Another file has the name of one that was to be created. It was left
    /// alone.
    #[error("there already is a file {0}")]
    Taken(String),

    /// The place has no room for a new file.
    #[error("there is no space left for {0}")]
    Full(String),

    /// The storage changed a new file when it took it in. SharePoint does so
    /// with some Office documents. The copy is there, but it is no copy.
    #[error("{0} was changed when it was stored")]
    Altered(String),

    /// The storage hands out something else than what it says it has. OneDrive
    /// does so for Live Photos, whose video part is missing in a download.
    #[error("{0} is not handed out as it is stored")]
    NotWhole(String),

    /// The file is no picture, or none that Unikat understands.
    #[error("there is no picture of {0}")]
    NoPicture(String),

    /// The server cannot be reached or stopped answering.
    #[error("no connection: {0}")]
    Offline(String),

    /// The server answered, but did not do what it was asked for.
    #[error("the server refused: {0}")]
    Refused(String),

    /// The account has to be signed in to again.
    #[error("the account is signed out")]
    SignedOut,

    /// The user did not allow Unikat to use the account.
    #[error("access was not allowed")]
    Declined,

    /// The organization of the account lets only its administrators allow
    /// apps. They can do that at this address.
    #[error("an administrator has to allow Unikat first")]
    AdminConsent(url::Url),

    /// The system's keychain did not do what it was asked for.
    #[error("the keychain failed: {0}")]
    Secrets(String),

    /// The log of a run cannot be written or read. Without it, nothing is
    /// deleted.
    #[error("the log failed: {0}")]
    Log(String),

    /// One place is synchronized with the other by now, so nothing in them can
    /// be deleted.
    #[error("the places are synchronized with each other")]
    Synced,

    /// Something in Unikat itself went wrong.
    #[error("internal error: {0}")]
    Internal(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
