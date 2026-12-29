//! Runs Tesseract, a free program that reads text in pictures. It works offline.

use std::env;
use std::fs::{self, File};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use image::{DynamicImage, ImageFormat, RgbImage};
use lopdf::Document;
use tempfile::TempDir;

use super::spelling::{modern_text, modernize};
use crate::pdf::{PdfError, Progress};

const PROGRAM: &str = "tesseract.exe";
/// Where its installer puts it, for everyone or for one user.
const USUAL_FOLDERS: [(&str, &str); 2] =
    [("ProgramFiles", "Tesseract-OCR"), ("LOCALAPPDATA", r"Programs\Tesseract-OCR")];
/// From the Windows API: no black window, and other programs go first.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
/// How often to see whether it is done, or should stop.
const PATIENCE: Duration = Duration::from_millis(40);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Malayalam,
}

impl Language {
    fn code(self) -> &'static str {
        match self {
            Self::English => "eng",
            Self::Malayalam => "mal",
        }
    }
}

/// What was read on a page.
pub struct PageText {
    /// A PDF with one page that has only the text, each word in its place.
    pub layer: Document,
    /// The same text in lines.
    pub plain: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    folder: PathBuf,
    languages: Vec<Language>,
}

impl Engine {
    /// The installed Tesseract, if there is one. This can take a while if a folder is on a network.
    pub fn find() -> Option<Self> {
        let usual = USUAL_FOLDERS
            .iter()
            .filter_map(|(root, name)| Some(PathBuf::from(env::var_os(root)?).join(name)));
        let on_path = env::var_os("PATH").unwrap_or_default();
        usual.chain(env::split_paths(&on_path)).find_map(Self::in_folder)
    }

    pub fn in_folder(folder: PathBuf) -> Option<Self> {
        // A relative folder would depend on where the app was started.
        if !folder.is_absolute() || !folder.join(PROGRAM).is_file() {
            return None;
        }
        let is_installed = |language: &Language| {
            folder.join("tessdata").join(format!("{}.traineddata", language.code())).is_file()
        };
        let languages = [Language::English, Language::Malayalam].into_iter().filter(is_installed).collect();
        Some(Self { folder, languages })
    }

    pub fn knows(&self, language: Language) -> bool {
        self.languages.contains(&language)
    }

    pub fn read(
        &self,
        picture: &RgbImage,
        dots_per_inch: u32,
        languages: &[Language],
        progress: &Progress,
    ) -> Result<PageText, PdfError> {
        let failed =
            |error: io::Error| PdfError::TextRecognition(format!("The text could not be read: {error}"));
        let folder = TempDir::new().map_err(failed)?;
        let gray = DynamicImage::from(picture.clone()).into_luma8();
        gray.save_with_format(folder.path().join("page.png"), ImageFormat::Png)
            .map_err(|error| failed(io::Error::other(error)))?;

        let codes: Vec<&str> = languages.iter().map(|language| language.code()).collect();
        let messages = File::create(folder.path().join("messages.txt")).map_err(failed)?;
        let mut command = Command::new(self.folder.join(PROGRAM));
        command
            // Plain names, because it can't open every folder name that Windows allows.
            .current_dir(folder.path())
            .args(["page.png", "text", "-l", &codes.join("+"), "--dpi", &dots_per_inch.to_string()])
            .arg("--tessdata-dir")
            .arg(self.folder.join("tessdata"))
            .args(["-c", "textonly_pdf=1", "pdf", "txt"])
            // Several pages are read at once, which is faster than sharing the work on each.
            .env("OMP_THREAD_LIMIT", "1")
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(messages);
        if !run(&mut command, progress)?.success() {
            return Err(PdfError::TextRecognition(explanation(folder.path())));
        }
        let unusable = |error| PdfError::TextRecognition(format!("The text could not be used: {error}"));
        let mut layer = Document::load(folder.path().join("text.pdf")).map_err(unusable)?;
        modernize(&mut layer).map_err(unusable)?;
        let plain = fs::read_to_string(folder.path().join("text.txt")).map_err(failed)?;
        Ok(PageText { layer, plain: modern_text(&plain) })
    }
}

/// Waits until the program is done, and ends it if the user stops the job.
fn run(command: &mut Command, progress: &Progress) -> Result<ExitStatus, PdfError> {
    let failed = |error: io::Error| PdfError::TextRecognition(format!("Tesseract could not be run: {error}"));
    let mut child = command.spawn().map_err(failed)?;
    loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            return Ok(status);
        }
        if let Err(cancelled) = progress.check() {
            // It may have finished by itself just now, and then there is nothing to end.
            let _ = child.kill();
            let _ = child.wait();
            return Err(cancelled);
        }
        thread::sleep(PATIENCE);
    }
}

fn explanation(folder: &Path) -> String {
    let messages = fs::read(folder.join("messages.txt")).unwrap_or_default();
    let messages = String::from_utf8_lossy(&messages);
    let last = messages.lines().map(str::trim).rfind(|line| !line.is_empty());
    format!("Tesseract could not read the text: {}", last.unwrap_or("it gave no reason"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_installed() {
        let dir = TempDir::new().unwrap();
        assert_eq!(Engine::in_folder(dir.path().to_path_buf()), None);
        fs::write(dir.path().join(PROGRAM), "").unwrap();
        fs::create_dir(dir.path().join("tessdata")).unwrap();
        fs::write(dir.path().join("tessdata/eng.traineddata"), "").unwrap();

        let engine = Engine::in_folder(dir.path().to_path_buf()).unwrap();

        assert!(engine.knows(Language::English));
        assert!(!engine.knows(Language::Malayalam));
    }

    #[test]
    fn stops_the_program_when_the_user_cancels() {
        let progress = Progress::default();
        progress.cancel();
        let mut command = Command::new("ping");
        command.args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        let start = std::time::Instant::now();

        let result = run(&mut command, &progress);

        assert!(matches!(result, Err(PdfError::Cancelled)));
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
