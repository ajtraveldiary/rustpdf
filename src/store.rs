//! Small text files in which the app remembers things, on this PC only.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

/// Where the app keeps a file for the person using this PC. None if Windows doesn't say.
pub fn of_this_user(name: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join("Toolkit").join(name))
}

/// What is in the file. There being none yet is normal.
pub fn read(store: &Path) -> io::Result<String> {
    let bytes = match fs::read(store) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        result => result?,
    };
    let text = String::from_utf8_lossy(&bytes);
    // Some editors start a file with this mark.
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

/// Replaces the file in one go, so a crash never leaves half of it.
pub fn save(store: &Path, text: &str) -> io::Result<()> {
    let folder = store.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(store).map_err(|error| error.error)?;
    Ok(())
}
