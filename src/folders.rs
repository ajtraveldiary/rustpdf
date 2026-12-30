//! Folders that Windows keeps for the user.

use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

/// The Documents folder, wherever the user or OneDrive moved it. Empty if Windows doesn't say.
pub fn documents() -> PathBuf {
    // SAFETY: Windows gives a text that is ours to free, and it is copied before that.
    unsafe {
        let Ok(path) = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None) else {
            return PathBuf::new();
        };
        let documents = path.to_string().map(PathBuf::from).unwrap_or_default();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        documents
    }
}
