//! Makes white paper white. Scanners often send it a little grey, and tinted.

use std::array;
use std::io;
use std::path::{Path, PathBuf};

use image::{Rgb, RgbImage};

use super::{PaperSource, Picture, ScanError};
use crate::store;

/// This part of the sheet, in hundredths, may come out less than white. The lamp is not equally bright
/// everywhere, so with the average as white, half of the paper would stay grey.
const DARKER_PART: u64 = 10;
/// Along each side, this part of the sheet is not looked at, because its edge can throw a shadow.
const EDGE_PART: u32 = 10;
/// Paper that is darker than this is not white.
const DARKEST_WHITE: u8 = 150;
/// Colours that differ more than this are those of the paper, not of the scanner.
const MOST_TINT: u8 = 50;
/// On a blank sheet, nearly nothing is this much darker than the rest.
const MOST_SHADE: u8 = 50;

/// How much red, green and blue a scanner sends for white paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct White([u8; 3]);

impl White {
    /// Measures a scan of a blank white sheet.
    pub fn of_sheet(picture: &Picture) -> Result<Self, ScanError> {
        let sheet = picture.read()?.into_rgb8();
        let counts = count_lights(&sheet);
        let white = counts.map(|counts| light_at(&counts, DARKER_PART));
        let has_marks = counts.iter().any(|counts| light_at(counts, 50) - light_at(counts, 1) > MOST_SHADE);
        let (least, most) =
            white.iter().fold((u8::MAX, 0), |(least, most), light| (least.min(*light), most.max(*light)));
        if has_marks || least < DARKEST_WHITE || most - least > MOST_TINT {
            return Err(ScanError::NotBlank);
        }
        Ok(Self(white))
    }

    /// Makes everything lighter by as much as paper needs to become white. Black stays black.
    pub fn correct(self, mut page: RgbImage) -> RgbImage {
        let lighter: [[u8; 256]; 3] = self.0.map(|white| {
            let white = usize::from(white.max(1));
            array::from_fn(|light| ((light * 255 + white / 2) / white).min(255) as u8)
        });
        for Rgb(pixel) in page.pixels_mut() {
            *pixel = array::from_fn(|color| lighter[color][usize::from(pixel[color])]);
        }
        page
    }
}

/// How often each amount of red, green and blue is on the sheet, without its edges.
fn count_lights(sheet: &RgbImage) -> [[u64; 256]; 3] {
    let (left, top) = (sheet.width() / EDGE_PART, sheet.height() / EDGE_PART);
    let (across, down) = (left..sheet.width() - left, top..sheet.height() - top);
    let mut counts = [[0; 256]; 3];
    for (_, _, Rgb(pixel)) in
        sheet.enumerate_pixels().filter(|(x, y, _)| across.contains(x) && down.contains(y))
    {
        for (counts, light) in counts.iter_mut().zip(pixel) {
            counts[usize::from(*light)] += 1;
        }
    }
    counts
}

/// The light that `part` hundredths of the pixels don't go beyond.
fn light_at(counts: &[u64; 256], part: u64) -> u8 {
    let wanted = counts.iter().sum::<u64>() * part / 100;
    let mut seen = 0;
    let found = counts.iter().position(|count| {
        seen += count;
        seen > wanted
    });
    found.and_then(|light| light.try_into().ok()).unwrap_or(u8::MAX)
}

/// The white of one scanner. Its glass and its feeder look at paper with different parts.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Known {
    scanner: String,
    is_feeder: bool,
    white: White,
}

impl Known {
    fn is_of(&self, scanner: &str, source: PaperSource) -> bool {
        self.scanner == scanner && self.is_feeder == source.is_feeder()
    }

    fn to_line(&self) -> String {
        let White([red, green, blue]) = self.white;
        let place = if self.is_feeder { "feeder" } else { "glass" };
        format!("{place}\t{red}\t{green}\t{blue}\t{}\n", self.scanner)
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(5, '\t');
        let is_feeder = match parts.next()? {
            "feeder" => true,
            "glass" => false,
            _ => return None,
        };
        let mut light = || parts.next()?.parse().ok().filter(|light| *light >= DARKEST_WHITE);
        let white = White([light()?, light()?, light()?]);
        let scanner = parts.next().filter(|scanner| !scanner.is_empty())?.to_string();
        Some(Self { scanner, is_feeder, white })
    }
}

/// The whites that were measured. Changes are saved at once.
#[derive(Default)]
pub struct Whites {
    known: Vec<Known>,
    /// Where they are kept. Without it, they are forgotten when the app closes.
    store: Option<PathBuf>,
}

impl Whites {
    /// Those of the person using this PC.
    pub fn of_this_user() -> Self {
        store::of_this_user("white.tsv").map_or_else(Self::default, Self::load)
    }

    pub fn load(store: PathBuf) -> Self {
        let known = read(&store).unwrap_or_else(|error| {
            eprintln!("could not read {}: {error}", store.display());
            Vec::new()
        });
        Self { known, store: Some(store) }
    }

    pub fn get(&self, scanner: &str, source: PaperSource) -> Option<White> {
        self.known.iter().find(|known| known.is_of(scanner, source)).map(|known| known.white)
    }

    /// Remembers a white, or forgets it. If it can't be saved, it still counts until the next change.
    pub fn set(&mut self, scanner: &str, source: PaperSource, white: Option<White>) -> io::Result<()> {
        // Another window of the app may have added to the file.
        let on_disk = self.store.as_deref().map(read).transpose();
        let known = on_disk.as_ref().ok().cloned().flatten().unwrap_or_else(|| self.known.clone());
        let new = white.map(|white| Known { scanner: scanner.into(), is_feeder: source.is_feeder(), white });
        self.known = known.into_iter().filter(|known| !known.is_of(scanner, source)).chain(new).collect();
        // Saving over a file that could not be read would wipe it out.
        on_disk?;
        let text: String = self.known.iter().map(Known::to_line).collect();
        self.store.as_ref().map_or(Ok(()), |path| store::save(path, &text))
    }
}

/// A line that makes no sense is left out.
fn read(path: &Path) -> io::Result<Vec<Known>> {
    Ok(store::read(path)?.lines().filter_map(Known::from_line).collect())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;

    use image::ImageFormat;
    use tempfile::TempDir;

    use super::*;

    /// What a real scanner sent for white paper.
    const TINTED: Rgb<u8> = Rgb([231, 226, 239]);
    const INK: Rgb<u8> = Rgb([80, 78, 79]);

    fn picture(page: &RgbImage) -> Picture {
        let mut bmp = Cursor::new(Vec::new());
        page.write_to(&mut bmp, ImageFormat::Bmp).unwrap();
        Picture { bmp: bmp.into_inner(), dots_per_inch: 100 }
    }

    fn measure(page: &RgbImage) -> Result<White, ScanError> {
        White::of_sheet(&picture(page))
    }

    #[test]
    fn tinted_paper_becomes_white_and_ink_stays_dark() {
        let white = measure(&RgbImage::from_pixel(100, 100, TINTED)).unwrap();
        let page = RgbImage::from_fn(3, 1, |x, _| [TINTED, INK, Rgb([0; 3])][x as usize]);

        let page = white.correct(page);

        assert_eq!(*page.get_pixel(0, 0), Rgb([255; 3]));
        let Rgb(ink) = *page.get_pixel(1, 0);
        assert!(ink.iter().all(|light| (84..=89).contains(light)), "{ink:?}");
        assert_eq!(*page.get_pixel(2, 0), Rgb([0; 3]));
    }

    #[test]
    fn paper_that_is_lit_unevenly_becomes_white_everywhere() {
        // From one side to the other, as on a real scanner.
        let sheet = RgbImage::from_fn(200, 50, |x, _| Rgb(TINTED.0.map(|light| light - 4 + (x / 25) as u8)));

        let page = measure(&sheet).unwrap().correct(sheet);

        let darkest = page.pixels().flat_map(|pixel| pixel.0).min().unwrap();
        assert!(darkest >= 252, "{darkest}");
    }

    #[test]
    fn a_shadow_along_the_edge_does_not_matter() {
        let sheet = RgbImage::from_fn(200, 200, |x, _| if x < 15 { INK } else { TINTED });

        assert_eq!(measure(&sheet).unwrap(), White(TINTED.0));
    }

    #[test]
    fn only_a_blank_white_sheet_is_taken() {
        let printed = RgbImage::from_fn(100, 100, |_, y| if y % 20 == 0 { INK } else { TINTED });
        let yellow = RgbImage::from_pixel(100, 100, Rgb([250, 240, 160]));
        let dark = RgbImage::from_pixel(100, 100, Rgb([90; 3]));

        for (name, sheet) in [("printed", printed), ("yellow", yellow), ("dark", dark)] {
            let result = measure(&sheet);
            assert!(matches!(result, Err(ScanError::NotBlank)), "{name}: {result:?}");
        }
    }

    #[test]
    fn whites_are_remembered_for_each_scanner_and_place() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("new folder").join("white.tsv");
        let (one, other) = (White([231, 226, 239]), White([240, 241, 242]));
        let mut whites = Whites::load(store.clone());
        whites.set("a", PaperSource::Feeder, Some(one)).unwrap();
        // Another window of the app.
        Whites::load(store.clone()).set("a", PaperSource::Glass, Some(other)).unwrap();
        whites.set("b", PaperSource::Glass, Some(one)).unwrap();
        whites.set("b", PaperSource::Glass, None).unwrap();

        let whites = Whites::load(store);

        assert_eq!(whites.get("a", PaperSource::FeederBothSides), Some(one));
        assert_eq!(whites.get("a", PaperSource::Glass), Some(other));
        assert_eq!(whites.get("b", PaperSource::Glass), None);
    }

    #[test]
    fn a_damaged_file_loses_only_its_bad_lines() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("white.tsv");
        fs::write(&store, "nonsense\nglass\t0\t0\t0\ta\nglass\t231\t226\n\nfeeder\t231\t226\t239\ta\n")
            .unwrap();

        let whites = Whites::load(store);

        assert_eq!(whites.get("a", PaperSource::Glass), None, "black can't be white");
        assert_eq!(whites.get("a", PaperSource::Feeder), Some(White([231, 226, 239])));
    }

    #[test]
    fn a_white_that_cannot_be_saved_still_counts() {
        let dir = TempDir::new().unwrap();
        let in_the_way = dir.path().join("file");
        fs::write(&in_the_way, "").unwrap();
        let mut whites = Whites::load(in_the_way.join("white.tsv"));
        let white = White([231, 226, 239]);

        assert!(whites.set("a", PaperSource::Glass, Some(white)).is_err());
        assert_eq!(whites.get("a", PaperSource::Glass), Some(white));
    }
}
