//! Uses the scanners that are connected to this PC, so it only runs when asked for:
//! `cargo test --test real_scanner -- --ignored --nocapture --test-threads=1`

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tempfile::TempDir;
use toolkit::scanner::{
    Abilities, ColorMode, PaperSource, ScanError, ScannedPage, Scanner, Scanners, Settings, WindowsScanners,
    save_page,
};

fn scanners() -> Vec<Scanner> {
    let scanners = WindowsScanners.list().unwrap();
    assert!(!scanners.is_empty(), "Windows lists no scanner");
    scanners
}

/// Or none, if it is on another network or off.
fn abilities(scanner: &Scanner) -> Option<Abilities> {
    match WindowsScanners.abilities(scanner) {
        Err(ScanError::Offline) => {
            println!("{}: does not answer", scanner.name);
            None
        }
        abilities => Some(abilities.unwrap()),
    }
}

fn scan(scanner: &Scanner, settings: Settings) -> Result<Vec<ScannedPage>, ScanError> {
    let dir = TempDir::new().unwrap();
    let pages = Arc::new(Mutex::new(Vec::new()));
    let (delivered, folder) = (pages.clone(), dir.path().to_path_buf());
    let deliver = Box::new(move |picture| {
        let mut delivered = delivered.lock().unwrap();
        let page = save_page(&picture, settings.color, None, &folder, delivered.len() + 1)?;
        delivered.push(page);
        Ok(())
    });
    WindowsScanners.scan(scanner, settings, &Arc::new(AtomicBool::new(false)), deliver)?;
    let pages = std::mem::take(&mut *pages.lock().unwrap());
    Ok(pages)
}

#[test]
#[ignore = "needs a scanner"]
fn says_what_it_can_do() {
    for scanner in scanners() {
        let Some(abilities) = abilities(&scanner) else {
            continue;
        };
        println!("{}: {abilities:?}", scanner.name);
        assert!(abilities.trays.iter().all(|tray| !tray.colors.is_empty() && !tray.resolutions.is_empty()));
    }
}

#[test]
#[ignore = "needs a scanner, and scans whatever is in it"]
fn scans_from_every_place_that_has_paper() {
    for scanner in scanners() {
        let Some(abilities) = abilities(&scanner) else {
            continue;
        };
        // The glass, or else both sides if it can: a feeder is empty after the first time.
        let source = abilities.trays.iter().map(|tray| tray.source).max_by_key(|source| match source {
            PaperSource::Glass => 2,
            PaperSource::FeederBothSides => 1,
            PaperSource::Feeder => 0,
        });
        let source = source.unwrap();
        let wanted = Settings { source, color: ColorMode::Gray, dots_per_inch: 100, ..Settings::default() };
        let settings = wanted.fitted(&abilities);
        let start = Instant::now();
        let pages = match scan(&scanner, settings) {
            Err(ScanError::NoPaper) => {
                println!("{}: no paper in it", scanner.name);
                continue;
            }
            pages => pages.unwrap(),
        };
        println!("{} from {source:?}: {} pages in {:?}", scanner.name, pages.len(), start.elapsed());
        for page in &pages {
            println!("  {} x {} at {}, {:?}", page.width, page.height, page.dots_per_inch, page.color);
            let ratio = f64::from(page.width) / f64::from(page.height);
            assert!((ratio - 0.707).abs() < 0.02, "it has the shape of A4");
        }
        assert!(source != PaperSource::FeederBothSides || pages.len() % 2 == 0, "each sheet has two sides");
    }
}
