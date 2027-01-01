//! Puts a new program file in the place of the one that is running.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use tempfile::TempPath;

use super::UpdateError;
use super::server::{Download, Release, Server};

/// How often to try to remove the old program, which may take a moment to close.
const ATTEMPTS: u32 = 20;
const BETWEEN_ATTEMPTS: Duration = Duration::from_millis(500);

/// What the name of a download starts and ends with.
const NEW: (&str, &str) = ("toolkit-", ".new.exe");
/// No download takes this long, so nobody is waiting for it any more.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

/// Downloads the release and puts it in the place of `program`. If anything goes wrong, `program` stays.
pub fn install(
    server: &Server,
    release: &Release,
    program: &Path,
    progress: &Download,
) -> Result<(), UpdateError> {
    let new = fetch(server, release, folder_of(program), progress)?;
    progress.start_installing()?;
    swap(program, new).map_err(UpdateError::Install)
}

/// The download is in a file of its own, because another window may be updating too. It is in the same folder
/// as the program, so that it only has to be renamed, and is removed if that doesn't happen.
fn fetch(
    server: &Server,
    release: &Release,
    folder: &Path,
    progress: &Download,
) -> Result<TempPath, UpdateError> {
    let (start, end) = NEW;
    let file = tempfile::Builder::new().prefix(start).suffix(end).tempfile_in(folder);
    let mut file = file.map_err(UpdateError::Install)?;
    server.download(release, &mut file, progress)?;
    file.as_file().sync_all().map_err(UpdateError::Install)?;
    Ok(file.into_temp_path())
}

fn folder_of(program: &Path) -> &Path {
    program.parent().unwrap_or(Path::new("."))
}

/// Windows doesn't let a running program be overwritten, but it can be renamed.
fn swap(program: &Path, new: TempPath) -> io::Result<()> {
    let old = beside(program, "old");
    fs::rename(program, &old)?;
    new.persist(program).map_err(|problem| {
        if let Err(error) = fs::rename(&old, program) {
            eprintln!("could not put the program back: {error}");
        }
        problem.error
    })
}

/// Removes what earlier updates left: the program from before, and downloads that were cut off because the app
/// was closed. Returns at once.
pub fn remove_leftovers(program: &Path) {
    remove_abandoned(folder_of(program));
    let old = beside(program, "old");
    if !old.exists() {
        return;
    }
    thread::spawn(move || {
        for _ in 0..ATTEMPTS {
            if fs::remove_file(&old).is_ok() {
                return;
            }
            thread::sleep(BETWEEN_ATTEMPTS);
        }
    });
}

fn remove_abandoned(folder: &Path) {
    let is_download = |name: &OsStr| {
        let name = name.to_string_lossy();
        name.starts_with(NEW.0) && name.ends_with(NEW.1)
    };
    let is_old = |file: &fs::DirEntry| {
        let changed = file.metadata().and_then(|about| about.modified());
        changed.is_ok_and(|changed| changed.elapsed().is_ok_and(|age| age > ABANDONED))
    };
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    for file in files.filter(|file| is_download(&file.file_name()) && is_old(file)) {
        // It takes some space, but does no harm, and there is another chance next time.
        let _ = fs::remove_file(file.path());
    }
}

/// "toolkit.exe" becomes "toolkit.old.exe".
fn beside(program: &Path, word: &str) -> PathBuf {
    program.with_extension(format!("{word}.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_stays_if_the_new_one_can_not_take_its_place() {
        let dir = tempfile::TempDir::new().unwrap();
        let program = dir.path().join("toolkit.exe");
        fs::write(&program, "running").unwrap();

        let missing = TempPath::try_from_path(dir.path().join("missing.exe")).unwrap();
        swap(&program, missing).unwrap_err();

        assert_eq!(fs::read_to_string(&program).unwrap(), "running");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn the_old_program_is_removed_later() {
        let dir = tempfile::TempDir::new().unwrap();
        let program = dir.path().join("toolkit.exe");
        let old = dir.path().join("toolkit.old.exe");
        fs::write(&program, "new").unwrap();
        fs::write(&old, "old").unwrap();

        remove_leftovers(&program);

        let gone = (0..200).any(|_| {
            thread::sleep(Duration::from_millis(10));
            !old.exists()
        });
        assert!(gone && program.exists());
    }

    #[test]
    fn only_downloads_that_were_given_up_on_are_removed() {
        let dir = tempfile::TempDir::new().unwrap();
        let [abandoned, busy, other] = ["toolkit-a.new.exe", "toolkit-b.new.exe", "toolkit-before.exe"]
            .map(|name| dir.path().join(name));
        for path in [&abandoned, &busy, &other] {
            fs::write(path, "program").unwrap();
        }
        let long_ago = std::time::SystemTime::now() - 2 * ABANDONED;
        for path in [&abandoned, &other] {
            fs::File::options().write(true).open(path).unwrap().set_modified(long_ago).unwrap();
        }

        remove_abandoned(dir.path());

        assert!(!abandoned.exists() && busy.exists() && other.exists());
    }
}
