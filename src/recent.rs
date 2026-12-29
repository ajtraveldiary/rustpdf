//! The files the tools made lately, remembered on this PC only.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tempfile::NamedTempFile;

const MAX_FILES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFile {
    pub path: PathBuf,
    /// What it was made from, such as "4 PDFs, 14 pages".
    pub summary: String,
    /// Seconds since 1970.
    made_at: u64,
}

impl RecentFile {
    pub fn age(&self) -> String {
        age_text(now().saturating_sub(self.made_at))
    }

    /// One line of the list on disk. Windows does not allow tabs or line breaks in a path.
    fn to_line(&self) -> Option<String> {
        let path = self.path.to_str()?;
        Some(format!("{}\t{}\t{path}\n", self.made_at, self.summary))
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, '\t');
        let made_at = parts.next()?.parse().ok()?;
        let summary = parts.next()?.to_string();
        let path = parts.next().filter(|path| !path.is_empty())?.into();
        Some(Self { path, summary, made_at })
    }
}

/// Newest first. Changes are saved at once.
#[derive(Default)]
pub struct RecentFiles {
    files: Vec<RecentFile>,
    /// Where the list is kept. Without it, the list is forgotten when the app closes.
    store: Option<PathBuf>,
    /// Why the list could not be saved.
    problem: Option<String>,
}

impl RecentFiles {
    /// The list of the person using this PC.
    pub fn of_this_user() -> Self {
        let folder = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        folder.map_or_else(Self::default, |folder| Self::load(folder.join("Toolkit").join("recent.tsv")))
    }

    pub fn load(store: PathBuf) -> Self {
        let (files, problem) = match read(&store) {
            Ok(files) => (files, None),
            Err(error) => (Vec::new(), Some(format!("The list of recent files could not be read: {error}"))),
        };
        Self { files, store: Some(store), problem }
    }

    pub fn files(&self) -> &[RecentFile] {
        &self.files
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn add(&mut self, path: PathBuf, summary: String) {
        let newest = RecentFile { path: path.clone(), summary, made_at: now() };
        self.change(|files| {
            let older = files.into_iter().filter(|file| file.path != path);
            std::iter::once(newest).chain(older).take(MAX_FILES).collect()
        });
    }

    pub fn remove(&mut self, path: &Path) {
        self.change(|files| files.into_iter().filter(|file| file.path != path).collect());
    }

    pub fn clear(&mut self) {
        self.replace(Vec::new());
    }

    /// Starts from the list on disk, because another window of the app may have added to it.
    fn change(&mut self, change: impl FnOnce(Vec<RecentFile>) -> Vec<RecentFile>) {
        match self.store.as_deref().map(read) {
            Some(Ok(files)) => self.replace(change(files)),
            None => self.replace(change(self.files.clone())),
            // Saving now would wipe out whatever is in the list that could not be read.
            Some(Err(error)) => {
                self.files = change(self.files.clone());
                self.problem = Some(format!("This list could not be saved: {error}"));
            }
        }
    }

    fn replace(&mut self, files: Vec<RecentFile>) {
        self.files = files;
        let saved = self.store.as_ref().map_or(Ok(()), |store| save(store, &self.files));
        self.problem = saved.err().map(|error| format!("This list could not be saved: {error}"));
    }
}

/// The list on disk. There being none yet is normal, and a line that makes no sense is left out.
fn read(store: &Path) -> io::Result<Vec<RecentFile>> {
    let bytes = match fs::read(store) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        result => result?,
    };
    let text = String::from_utf8_lossy(&bytes);
    // Some editors start a file with this mark.
    let text = text.trim_start_matches('\u{feff}');
    Ok(text.lines().filter_map(RecentFile::from_line).take(MAX_FILES).collect())
}

/// Replaces the list in one go, so a crash never leaves half of it.
fn save(store: &Path, files: &[RecentFile]) -> io::Result<()> {
    let folder = store.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let text: String = files.iter().filter_map(RecentFile::to_line).collect();
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(store).map_err(|error| error.error)?;
    Ok(())
}

fn now() -> u64 {
    // A clock set before 1970 only makes the ages wrong.
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn age_text(seconds: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let (count, unit) = match seconds {
        ..MINUTE => return "Just now".to_string(),
        MINUTE..HOUR => (seconds / MINUTE, "minute"),
        HOUR..DAY => (seconds / HOUR, "hour"),
        _ => (seconds / DAY, "day"),
    };
    if count == 1 { format!("1 {unit} ago") } else { format!("{count} {unit}s ago") }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn paths(recent: &RecentFiles) -> Vec<&str> {
        recent.files().iter().filter_map(|file| file.path.to_str()).collect()
    }

    #[test]
    fn remembers_files_after_a_restart() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("new folder").join("recent.tsv");
        let mut recent = RecentFiles::load(store.clone());
        recent.add("C:/one.pdf".into(), "2 PDFs, 3 pages".into());
        recent.add("C:/വാടക കരാർ.pdf".into(), "4 PDFs, 14 pages".into());

        let reloaded = RecentFiles::load(store);

        assert_eq!(recent.problem(), None);
        assert_eq!(paths(&reloaded), ["C:/വാടക കരാർ.pdf", "C:/one.pdf"]);
        assert_eq!(reloaded.files()[0].summary, "4 PDFs, 14 pages");
    }

    #[test]
    fn a_file_made_again_moves_to_the_top() {
        let mut recent = RecentFiles::default();
        for name in ["a.pdf", "b.pdf", "a.pdf"] {
            recent.add(name.into(), String::new());
        }

        assert_eq!(paths(&recent), ["a.pdf", "b.pdf"]);
    }

    #[test]
    fn keeps_only_the_newest() {
        let mut recent = RecentFiles::default();
        for number in 0..MAX_FILES + 3 {
            recent.add(format!("{number}.pdf").into(), String::new());
        }

        assert_eq!(recent.files().len(), MAX_FILES);
        assert_eq!(paths(&recent)[0], format!("{}.pdf", MAX_FILES + 2));
    }

    #[test]
    fn forgets_what_it_is_told_to() {
        let mut recent = RecentFiles::default();
        for name in ["a.pdf", "b.pdf", "c.pdf"] {
            recent.add(name.into(), String::new());
        }

        recent.remove(Path::new("b.pdf"));
        assert_eq!(paths(&recent), ["c.pdf", "a.pdf"]);
        recent.clear();
        assert!(recent.files().is_empty());
    }

    #[test]
    fn a_damaged_list_loses_only_its_bad_lines() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("recent.tsv");
        fs::write(&store, "nonsense\n5\t2 PDFs\tC:/good.pdf\nx\ty\tz\n7\tno path\n").unwrap();

        assert_eq!(paths(&RecentFiles::load(store)), ["C:/good.pdf"]);
    }

    #[test]
    fn a_list_saved_by_another_program_is_still_read() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("recent.tsv");
        fs::write(&store, b"\xef\xbb\xbf5\t2 PDFs\tC:/one.pdf\n6\t2 PDFs\tC:/caf\xe9.pdf\n").unwrap();

        assert_eq!(paths(&RecentFiles::load(store)), ["C:/one.pdf", "C:/caf\u{fffd}.pdf"]);
    }

    #[test]
    fn two_windows_keep_each_others_files() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("recent.tsv");
        let mut first = RecentFiles::load(store.clone());
        let mut second = RecentFiles::load(store.clone());

        first.add("a.pdf".into(), String::new());
        second.add("b.pdf".into(), String::new());

        assert_eq!(paths(&RecentFiles::load(store)), ["b.pdf", "a.pdf"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_list_that_cannot_be_read_is_not_overwritten() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = TempDir::new().unwrap();
        let store = dir.path().join("recent.tsv");
        fs::write(&store, "5\t2 PDFs\told.pdf\n").unwrap();
        // Others may delete or replace it, but not read it.
        const SHARE_DELETE: u32 = 4;
        let lock = fs::OpenOptions::new().read(true).share_mode(SHARE_DELETE).open(&store).unwrap();
        let mut recent = RecentFiles::load(store.clone());
        assert!(recent.problem().is_some());

        recent.add("new.pdf".into(), String::new());

        assert!(recent.problem().is_some());
        assert_eq!(paths(&recent), ["new.pdf"]);
        drop(lock);
        assert_eq!(paths(&RecentFiles::load(store)), ["old.pdf"]);
    }

    #[test]
    fn says_so_when_the_list_cannot_be_saved() {
        let dir = TempDir::new().unwrap();
        let in_the_way = dir.path().join("file");
        fs::write(&in_the_way, "").unwrap();
        let mut recent = RecentFiles::load(in_the_way.join("recent.tsv"));

        recent.add("a.pdf".into(), String::new());

        assert!(recent.problem().is_some());
        assert_eq!(paths(&recent), ["a.pdf"], "still listed until the app closes");
    }

    #[test]
    fn ages_read_naturally() {
        for (seconds, expected) in [
            (0, "Just now"),
            (59, "Just now"),
            (60, "1 minute ago"),
            (7_199, "1 hour ago"),
            (7_200, "2 hours ago"),
            (86_400, "1 day ago"),
            (864_000, "10 days ago"),
        ] {
            assert_eq!(age_text(seconds), expected);
        }
    }
}
