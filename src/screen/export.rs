//! Makes what a tool made smaller, before it gets its name.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use super::job::{Done, Work};
use crate::pdf::output::file_name;
use crate::pdf::{IfTaken, PdfError, Progress, check_output_is_not_an_input, save_file, save_folder};
use crate::tools::compress_pdf::{Level, compress, smaller_text};

/// Does `work`, then compresses the PDF it made, or each PDF in the folder it made. `inputs` are the files
/// it reads.
pub fn compressed(work: Work, level: Level, inputs: Vec<PathBuf>) -> Work {
    Box::new(move |output, if_taken, progress| {
        // The work itself can't check this, because it writes somewhere else.
        check_output_is_not_an_input(&inputs, output)?;
        let beside = output.parent().unwrap_or(Path::new("."));
        let folder = tempfile::Builder::new()
            .prefix("unfinished ")
            .tempdir_in(beside)
            .map_err(|error| PdfError::saving(output, error))?;
        // Messages name the file, so it already has the name it will get.
        let full = folder.path().join(file_name(output));
        let done = work(&full, IfTaken::Refuse, progress).map_err(|error| match error {
            // The folder will be gone by the time someone reads this.
            PdfError::Save { source, .. } => PdfError::saving(output, source),
            error => error,
        })?;
        let sizes = if full.is_dir() {
            compress_folder(&full, level, output, progress)?
        } else {
            compress_file(&full, level, output, if_taken, progress)?
        };
        Ok(Done { note: Some(sizes.note()), ..done })
    })
}

/// `work` itself for a file in full quality, or else what makes it smaller.
pub fn at_level(work: Work, level: Option<Level>, inputs: Vec<PathBuf>) -> Work {
    match level {
        Some(level) => compressed(work, level, inputs),
        None => work,
    }
}

/// In bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Sizes {
    before: u64,
    after: u64,
}

impl Sizes {
    fn and(self, other: Self) -> Self {
        Self { before: self.before + other.before, after: self.after + other.after }
    }

    fn note(self) -> String {
        if self.after < self.before {
            smaller_text(self.before, self.after)
        } else {
            "This can't get smaller, so it was exported in full quality.".to_string()
        }
    }
}

/// A PDF that would not get smaller is exported as it is. What there is to warn about was already found when
/// `full` was made.
fn compress_file(
    full: &Path,
    level: Level,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<Sizes, PdfError> {
    match compress(full, level.into(), output, if_taken, progress) {
        Ok(report) => Ok(Sizes { before: report.before, after: report.after }),
        Err(PdfError::AlreadySmall { .. }) => {
            let mut size = 0;
            save_file(output, if_taken, |writer| {
                size = io::copy(&mut File::open(full)?, writer)?;
                Ok(())
            })?;
            Ok(Sizes { before: size, after: size })
        }
        Err(error) => Err(error),
    }
}

fn compress_folder(full: &Path, level: Level, output: &Path, progress: &Progress) -> Result<Sizes, PdfError> {
    let files: Vec<PathBuf> = fs::read_dir(full)
        .and_then(|files| files.map(|file| Ok(file?.path())).collect())
        .map_err(|error| PdfError::saving(output, error))?;
    progress.begin(files.len());
    save_folder(output, |folder| {
        files.iter().try_fold(Sizes::default(), |sizes, file| {
            let smaller = folder.join(file_name(file));
            let size = compress_file(file, level, &smaller, IfTaken::Refuse, &progress.uncounted())?;
            progress.step()?;
            Ok(sizes.and(size))
        })
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn an_original_is_never_replaced_by_its_compressed_copy() {
        let dir = TempDir::new().unwrap();
        let original = dir.path().join("report.pdf");
        fs::write(&original, "mine").unwrap();
        let work: Work = Box::new(|_, _, _| panic!("nothing should be made"));

        let work = compressed(work, Level::Balanced, vec![original.clone()]);
        let result = work(&original, IfTaken::Replace, &Progress::default());

        assert!(matches!(result, Err(PdfError::OutputIsInput { .. })), "{result:?}");
        assert_eq!(fs::read(&original).unwrap(), b"mine");
    }

    #[test]
    fn nothing_stays_behind_when_the_work_fails() {
        let dir = TempDir::new().unwrap();
        let work: Work = Box::new(|output, _, _| {
            fs::write(output, "half").unwrap();
            Err(PdfError::Cancelled)
        });

        let result = compressed(work, Level::Small, Vec::new())(
            &dir.path().join("new.pdf"),
            IfTaken::Refuse,
            &Progress::default(),
        );

        assert!(matches!(result, Err(PdfError::Cancelled)), "{result:?}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
