//! UI-independent core of Unikat.
//!
//! The core knows nothing about any user interface: everything that decides
//! which files are the same and which of them go belongs here, so that it
//! can be tested without a window.
//!
//! * [`compare`] searches places for files with the same content, applies the
//!   rules to them and says which folders belong together.
//! * [`names`] compares paths and names across systems.
//! * [`onedrive`] signs in to OneDrive accounts and reads and deletes their
//!   files online.
//! * [`picture`] makes small pictures of files, to look at.
//! * [`place`] says where a search looks: a folder on this computer or in
//!   OneDrive, and which of two places is the source and which the target.
//! * [`rules`] is what the user decided for a search: what counts as a match
//!   and what happens to it.
//! * [`rule_sets`] keeps the rule sets the user saved.
//! * [`run`] deletes what was decided, and keeps a log of it.
//! * [`storage`] is the interface to the files of a place. Everything above
//!   it works the same for this computer and for OneDrive.
//! * [`quick_xor`] computes the checksum OneDrive has for its files.
//! * [`secrets`] keeps what only the system's keychain may know.
//! * [`paths`] says where Unikat keeps its own files, and [`file`] writes
//!   them so that a crash damages none.

pub mod compare;
pub mod error;
pub mod file;
mod http;
pub mod names;
pub mod onedrive;
pub mod paths;
pub mod picture;
pub mod place;
pub mod quick_xor;
pub mod rule_sets;
pub mod rules;
pub mod run;
pub mod secrets;
pub mod storage;

pub use error::{Error, Result};
