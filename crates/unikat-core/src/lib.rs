//! UI-independent core of Unikat.
//!
//! The core knows nothing about any user interface: everything that decides
//! which files are the same and which of them go belongs here, so that it
//! can be tested without a window.
//!
//! * [`compare`] searches places for files with the same content, applies the
//!   rules to them and says which folders belong together.
//! * [`names`] compares paths and names across systems.
//! * [`place`] says where a search looks: a folder on this computer or in
//!   OneDrive, and which of two places is the source and which the target.
//! * [`rules`] is what the user decided for a search: what counts as a match
//!   and what happens to it.
//! * [`storage`] is the interface to the files of a place. Everything above
//!   it works the same for this computer and for OneDrive.
//! * [`paths`] says where Unikat keeps its own files.

pub mod compare;
pub mod error;
pub mod names;
pub mod paths;
pub mod place;
pub mod rules;
pub mod storage;

pub use error::{Error, Result};
