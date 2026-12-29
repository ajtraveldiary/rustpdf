//! Turns what someone typed into a file name that Windows accepts.

use std::path::{Path, PathBuf};

const ENDING: &str = ".pdf";
const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
/// Names Windows keeps for devices, with any ending.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
/// Windows allows 255. This leaves room for a number and the ending.
const MAX_LENGTH: usize = 200;
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];

/// The file name for `typed`, or what is wrong with it.
pub fn pdf_name(typed: &str) -> Result<String, &'static str> {
    let name = typed.trim();
    let name = match name.len().checked_sub(ENDING.len()).and_then(|at| name.split_at_checked(at)) {
        Some((stem, ending)) if ending.eq_ignore_ascii_case(ENDING) => stem,
        _ => name,
    };
    // Windows drops these from the end of a name without saying so.
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return Err("Type a name for the merged PDF.");
    }
    if name.contains(|c: char| c.is_control() || FORBIDDEN.contains(&c)) {
        return Err("A file name can't contain \\ / : * ? \" < > |");
    }
    if name.encode_utf16().count() > MAX_LENGTH {
        return Err("That name is too long. Choose a shorter one.");
    }
    if is_device(name) {
        return Err("Windows keeps that name for itself. Choose another.");
    }
    Ok(format!("{name}{ENDING}"))
}

/// Like `name`, but numbered so that it does not replace a file in `folder`.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let stem = name.strip_suffix(ENDING).unwrap_or(name);
    let numbered = (2..u32::MAX).map(|number| folder.join(format!("{stem} ({number}){ENDING}")));
    std::iter::once(folder.join(name)).chain(numbered).find(|path| !path.exists()).unwrap_or_default()
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = |device: &str| {
        let number = stem.strip_prefix(device);
        number.is_some_and(|number| {
            let mut digits = number.chars();
            matches!(digits.next(), Some('1'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
        })
    };
    DEVICES.contains(&stem.as_str()) || NUMBERED_DEVICES.into_iter().any(numbered)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn adds_the_ending_once() {
        for (typed, expected) in [
            ("merged", "merged.pdf"),
            ("  Loan papers ", "Loan papers.pdf"),
            ("report.pdf", "report.pdf"),
            ("REPORT.PDF", "REPORT.pdf"),
            ("v1.2", "v1.2.pdf"),
            ("trailing. .", "trailing.pdf"),
            ("വാടക", "വാടക.pdf"),
            ("console", "console.pdf"),
            ("com10", "com10.pdf"),
        ] {
            assert_eq!(pdf_name(typed).as_deref(), Ok(expected), "{typed:?}");
        }
    }

    #[test]
    fn refuses_names_windows_cannot_use() {
        for typed in
            ["", "  ", ".pdf", "...", "a/b", "..\\up", "c:x", "why?", "tab\there", "con", "NUL.txt", "lpt1"]
        {
            assert!(pdf_name(typed).is_err(), "{typed:?}");
        }
    }

    #[test]
    fn numbers_a_name_that_is_taken() {
        let dir = TempDir::new().unwrap();
        assert_eq!(free_path(dir.path(), "a.pdf"), dir.path().join("a.pdf"));

        fs::write(dir.path().join("a.pdf"), "").unwrap();
        fs::write(dir.path().join("a (2).pdf"), "").unwrap();

        assert_eq!(free_path(dir.path(), "a.pdf"), dir.path().join("a (3).pdf"));
    }

    #[test]
    fn refuses_names_windows_would_not_save() {
        for typed in ["COM\u{b9}", "lpt\u{b3}.old", "conin$", &"a".repeat(201)] {
            assert!(pdf_name(typed).is_err(), "{typed}");
        }
        for typed in ["COM10", "Computer", &"a".repeat(200)] {
            assert!(pdf_name(typed).is_ok(), "{typed}");
        }
    }
}
