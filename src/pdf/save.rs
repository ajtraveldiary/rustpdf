//! Puts finished files on disk, so that a failed or stopped job never leaves half of one behind.

use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use lopdf::Document;
use tempfile::NamedTempFile;

use super::PdfError;
use super::output::file_name;

/// What to do with a file that already has the name of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfTaken {
    Refuse,
    Replace,
}

pub fn save_pdf(doc: &mut Document, output: &Path, if_taken: IfTaken) -> Result<(), PdfError> {
    save_file(output, if_taken, |writer| doc.save_modern(writer))
}

/// Writes to a temporary file first, and only then gives it its name.
pub fn save_file(
    output: &Path,
    if_taken: IfTaken,
    write: impl FnOnce(&mut BufWriter<&mut NamedTempFile>) -> io::Result<()>,
) -> Result<(), PdfError> {
    let save = || -> io::Result<()> {
        let mut file = NamedTempFile::new_in(folder_of(output))?;
        let mut writer = BufWriter::new(&mut file);
        write(&mut writer)?;
        writer.flush()?;
        drop(writer);
        // Reach the disk before replacing an older file, so a power cut cannot lose both.
        file.as_file().sync_all()?;
        // The work may have taken a while, so whether the name is free is only certain here.
        match if_taken {
            IfTaken::Refuse => file.persist_noclobber(output),
            IfTaken::Replace => file.persist(output),
        }
        .map_err(|error| error.error)?;
        Ok(())
    };
    save().map_err(|error| PdfError::saving(output, error))
}

/// Makes the folder `output` and lets `fill` put files in it. It must not exist yet. It only gets its name
/// once it is complete, and nothing is left of it if `fill` fails.
pub fn save_folder<T>(output: &Path, fill: impl FnOnce(&Path) -> Result<T, PdfError>) -> Result<T, PdfError> {
    let failed = |error| PdfError::saving(output, error);
    let refuse_if_taken = || match fs::symlink_metadata(output) {
        Ok(_) => Err(failed(io::ErrorKind::AlreadyExists.into())),
        Err(_) => Ok(()),
    };
    refuse_if_taken()?;
    let folder =
        tempfile::Builder::new().prefix("unfinished ").tempdir_in(folder_of(output)).map_err(failed)?;
    let filled = fill(folder.path())?;
    // Filling it may have taken a while.
    refuse_if_taken()?;
    fs::rename(folder.path(), output).map_err(failed)?;
    // It is not there any more under its old name, so there is nothing to remove.
    let _: PathBuf = folder.keep();
    Ok(filled)
}

/// Replacing an original with what was made from it could lose pages.
pub fn check_output_is_not_an_input(inputs: &[PathBuf], output: &Path) -> Result<(), PdfError> {
    // An output that does not exist yet cannot be an input.
    let Ok(output) = fs::canonicalize(output) else {
        return Ok(());
    };
    let is_input = inputs.iter().any(|input| fs::canonicalize(input).is_ok_and(|input| input == output));
    if is_input { Err(PdfError::OutputIsInput { file: file_name(&output) }) } else { Ok(()) }
}

fn folder_of(output: &Path) -> &Path {
    output.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_folder_that_could_not_be_filled_is_removed() {
        let dir = TempDir::new().unwrap();
        let output = dir.path().join("pages");

        let result = save_folder(&output, |folder| {
            fs::write(folder.join("page 1.png"), "half").unwrap();
            Err::<(), _>(PdfError::Cancelled)
        });

        assert!(matches!(result, Err(PdfError::Cancelled)));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_folder_that_exists_is_left_alone() {
        let dir = TempDir::new().unwrap();
        let output = dir.path().join("pages");
        fs::create_dir(&output).unwrap();
        fs::write(output.join("mine.txt"), "mine").unwrap();

        let result = save_folder(&output, |_| Ok(()));

        assert!(matches!(result, Err(PdfError::NameTaken { .. })), "{result:?}");
        assert_eq!(fs::read(output.join("mine.txt")).unwrap(), b"mine");
    }

    #[test]
    fn a_filled_folder_stays() {
        let dir = TempDir::new().unwrap();
        let output = dir.path().join("report. pages");

        save_folder(&output, |folder| {
            fs::write(folder.join("a"), "a").unwrap();
            Ok(())
        })
        .unwrap();

        assert!(output.join("a").exists());
    }
}
