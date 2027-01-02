//! Whether the app was installed as a Windows package, which is how the Microsoft Store installs it.

use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

/// Windows keeps the folder of a package read-only and updates it itself, so the app can't do that.
pub fn is_packaged() -> bool {
    let mut length = 0;
    // SAFETY: Without a buffer, Windows only writes the length that the name would need.
    let answer = unsafe { GetCurrentPackageFullName(&mut length, None) };
    answer != APPMODEL_ERROR_NO_PACKAGE
}

#[cfg(test)]
mod tests {
    use super::is_packaged;

    #[test]
    fn a_program_that_was_only_copied_is_not_a_package() {
        assert!(!is_packaged());
    }
}
