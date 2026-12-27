//! Where Unikat keeps its own files.

use std::path::PathBuf;

/// Overrides [`data_dir`], for tests and for trying something out without
/// touching the real settings.
pub const ENV: &str = "UNIKAT_DATA_DIR";

/// The folder for settings and logs.
pub fn data_dir() -> PathBuf {
    std::env::var_os(ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Unikat"))
}
