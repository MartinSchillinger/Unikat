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
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
