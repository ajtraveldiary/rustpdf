//! Getting pages from a scanner. Nothing here needs a window.

mod page;
mod white;
mod wia;

use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use image::{DynamicImage, ImageFormat};
use thiserror::Error;

pub use self::page::{ScannedPage, save_page};
pub use self::white::{White, Whites};
pub use self::wia::WindowsScanners;

/// Pictures with more than this would take hundreds of megabytes each.
pub const MOST_DOTS_PER_INCH: u32 = 600;
/// A paper size still counts as fitting when it is this much too large, in thousandths of an inch.
const TOLERANCE: u32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Color,
    Gray,
    BlackAndWhite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperSource {
    Glass,
    Feeder,
    FeederBothSides,
}

impl PaperSource {
    pub fn is_feeder(self) -> bool {
        self != Self::Glass
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperSize {
    A4,
    A5,
    Letter,
    Legal,
    /// As much as the scanner can see.
    Largest,
}

impl PaperSize {
    pub const ALL: [Self; 5] = [Self::A4, Self::A5, Self::Letter, Self::Legal, Self::Largest];

    /// Width and height in thousandths of an inch.
    fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::A4 => Some((8268, 11693)),
            Self::A5 => Some((5827, 8268)),
            Self::Letter => Some((8500, 11000)),
            Self::Legal => Some((8500, 14000)),
            Self::Largest => None,
        }
    }

    fn fits(self, (width, height): (u32, u32)) -> bool {
        self.size().is_none_or(|size| size.0 <= width + TOLERANCE && size.1 <= height + TOLERANCE)
    }

    /// The size to scan on a scanner that can see at most `largest`.
    fn within(self, largest: (u32, u32)) -> (u32, u32) {
        self.size().map_or(largest, |size| (size.0.min(largest.0), size.1.min(largest.1)))
    }
}

/// How to scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub source: PaperSource,
    pub size: PaperSize,
    pub color: ColorMode,
    pub dots_per_inch: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { source: PaperSource::Glass, size: PaperSize::A4, color: ColorMode::Color, dots_per_inch: 300 }
    }
}

impl Settings {
    /// The closest to these settings that the scanner can do.
    pub fn fitted(self, abilities: &Abilities) -> Self {
        let Some(tray) = abilities.tray(self.source).or(abilities.trays.first()) else {
            return self;
        };
        let color = Some(self.color).filter(|color| tray.colors.contains(color));
        let nearest = tray.resolutions.iter().min_by_key(|dots| dots.abs_diff(self.dots_per_inch));
        Self {
            source: tray.source,
            size: if self.size.fits(tray.largest) { self.size } else { PaperSize::Largest },
            color: color.or(tray.colors.first().copied()).unwrap_or(self.color),
            dots_per_inch: nearest.copied().unwrap_or(self.dots_per_inch),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanner {
    /// What Windows calls it.
    pub id: String,
    pub name: String,
}

/// One way for paper to get into a scanner, and what can be done with it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tray {
    pub source: PaperSource,
    pub colors: Vec<ColorMode>,
    pub resolutions: Vec<u32>,
    /// The largest paper, in thousandths of an inch.
    pub largest: (u32, u32),
}

impl Tray {
    pub fn sizes(&self) -> impl Iterator<Item = PaperSize> {
        PaperSize::ALL.into_iter().filter(|size| size.fits(self.largest))
    }
}

/// What a scanner can do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Abilities {
    pub trays: Vec<Tray>,
}

impl Abilities {
    pub fn tray(&self, source: PaperSource) -> Option<&Tray> {
        self.trays.iter().find(|tray| tray.source == source)
    }
}

/// A page as it comes from the scanner.
pub struct Picture {
    pub bmp: Vec<u8>,
    pub dots_per_inch: u32,
}

impl Picture {
    fn read(&self) -> Result<DynamicImage, ScanError> {
        let page = image::load_from_memory_with_format(&self.bmp, ImageFormat::Bmp)
            .map_err(|_| ScanError::Unreadable)?;
        let is_empty = page.width() == 0 || page.height() == 0 || self.dots_per_inch == 0;
        if is_empty { Err(ScanError::Unreadable) } else { Ok(page) }
    }
}

/// Takes in each page as it arrives. An error stops the scan.
pub type Deliver = Box<dyn FnMut(Picture) -> Result<(), ScanError> + Send>;

/// The scanners of this PC. Everything here can take long, so it is not for the window's own thread.
pub trait Scanners: Send + Sync {
    fn list(&self) -> Result<Vec<Scanner>, ScanError>;
    fn abilities(&self, scanner: &Scanner) -> Result<Abilities, ScanError>;
    /// Scans one page from the glass, or all pages in the feeder. Once `stop` is set, no more pages come.
    fn scan(
        &self,
        scanner: &Scanner,
        settings: Settings,
        stop: &Arc<AtomicBool>,
        deliver: Deliver,
    ) -> Result<(), ScanError>;
}

/// Why a scan did not work. The messages are shown to the user as they are.
#[derive(Debug, Error)]
pub enum ScanError {
    #[error("The scanner does not answer. Check that it is on, and connected to this PC or its network.")]
    Offline,
    #[error("The scanner is busy. Wait a moment, then try again.")]
    Busy,
    #[error("There is no paper in the feeder.")]
    NoPaper,
    #[error("Paper is stuck in the scanner. Take it out, then scan the pages that are missing.")]
    PaperJam,
    #[error("The scanner took in more than one sheet at once. Check which pages are missing.")]
    SeveralSheets,
    #[error("The scanner is open. Close its cover, then try again.")]
    CoverOpen,
    #[error("The scanner needs attention. Look at its display or lights.")]
    NeedsAttention,
    #[error("The scanner can't scan this way. Choose other settings.")]
    NotPossible,
    #[error("The scanner stopped without sending a page. Try again.")]
    NoPage,
    #[error("The scanner sent a page that can't be read. Scan it again.")]
    Unreadable,
    #[error("That sheet is not blank and white. Put in a clean white one, then try again.")]
    NotBlank,
    #[error("A scanned page could not be stored: {0}")]
    Store(io::Error),
    #[error("The scanner reported a problem: {0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    const BED: (u32, u32) = (8500, 11700);

    fn tray(source: PaperSource, colors: &[ColorMode], resolutions: &[u32]) -> Tray {
        Tray { source, colors: colors.to_vec(), resolutions: resolutions.to_vec(), largest: BED }
    }

    #[test]
    fn settings_a_scanner_can_do_stay_as_they_are() {
        let settings = Settings { color: ColorMode::Gray, dots_per_inch: 200, ..Settings::default() };
        let colors = [ColorMode::Color, ColorMode::Gray];
        let abilities = Abilities { trays: vec![tray(PaperSource::Glass, &colors, &[100, 200, 300])] };

        assert_eq!(settings.fitted(&abilities), settings);
    }

    #[test]
    fn other_settings_become_the_closest_ones() {
        let settings = Settings { size: PaperSize::Legal, dots_per_inch: 400, ..Settings::default() };
        let abilities = Abilities { trays: vec![tray(PaperSource::Feeder, &[ColorMode::Gray], &[150, 300])] };

        let expected = Settings {
            source: PaperSource::Feeder,
            size: PaperSize::Largest,
            color: ColorMode::Gray,
            dots_per_inch: 300,
        };
        assert_eq!(settings.fitted(&abilities), expected);
    }

    #[test]
    fn only_paper_that_fits_is_offered() {
        let sizes: Vec<_> = tray(PaperSource::Glass, &[], &[]).sizes().collect();

        assert_eq!(sizes, [PaperSize::A4, PaperSize::A5, PaperSize::Letter, PaperSize::Largest]);
        assert_eq!(PaperSize::A4.within((8200, 20000)), (8200, 11693), "never more than the scanner sees");
    }
}
