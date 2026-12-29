//! Lays out pictures on pages, one on each.

use std::path::{Path, PathBuf};

use image::metadata::Orientation;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use rayon::prelude::*;

use super::embed::{Embedded, embed};
use crate::pdf::workers::{LargeWork, on_all_cores};
use crate::pdf::{IfTaken, PdfError, Progress, check_output_is_not_an_input, save_pdf};

/// In points, of which there are 72 to an inch.
const A4: (f32, f32) = (595.28, 841.89);
/// Points for each pixel at 150 pixels to an inch.
const POINTS_PER_PIXEL: f32 = 72.0 / 150.0;
/// Some programs can't open larger pages.
const LONGEST_PAGE: f32 = 14_400.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageSize {
    /// Upright or on its side, whichever fits the picture best.
    #[default]
    A4,
    /// The shape of the picture, without borders.
    Picture,
}

/// Puts `inputs`, in order, in a new PDF at `output`.
pub fn join_pictures(
    inputs: &[PathBuf],
    size: PageSize,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<(), PdfError> {
    if inputs.is_empty() {
        return Err(PdfError::NoPagesChosen);
    }
    check_output_is_not_an_input(inputs, output)?;
    progress.begin(inputs.len());
    let large = LargeWork::default();
    let read = |path: &PathBuf| {
        progress.check()?;
        let picture = embed(path, &large)?;
        progress.step()?;
        Ok(picture)
    };
    let pictures: Vec<Embedded> =
        on_all_cores(|| inputs.par_iter().map(read).collect::<Result<_, PdfError>>())?;

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::with_capacity(pictures.len());
    for picture in pictures {
        let page = add_page(&mut doc, picture, size);
        let page = Dictionary::from_iter(page.into_iter().chain([(b"Parent".to_vec(), pages_id.into())]));
        kids.push(doc.add_object(page).into());
    }
    let pages = dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids };
    doc.objects.insert(pages_id, pages.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    save_pdf(&mut doc, output, if_taken)
}

fn add_page(doc: &mut Document, picture: Embedded, size: PageSize) -> Dictionary {
    let is_gray = picture.is_gray();
    let Embedded { mut image, mask, profile, orientation, width, height } = picture;
    if let Some(profile) = profile {
        let (colors, alternate) = if is_gray { (1, "DeviceGray") } else { (3, "DeviceRGB") };
        let mut profile = Stream::new(dictionary! { "N" => colors, "Alternate" => alternate }, profile);
        // Without compression it is only a little larger.
        let _ = profile.compress();
        let profile = doc.add_object(profile);
        image.dict.set("ColorSpace", vec!["ICCBased".into(), profile.into()]);
    }
    if let Some(mask) = mask {
        let mask = doc.add_object(mask);
        image.dict.set("SMask", mask);
    }
    let image = doc.add_object(image);

    let (width, height) = (width as f32, height as f32);
    let seen = if is_on_its_side(orientation) { (height, width) } else { (width, height) };
    let (page, place) = lay_out(seen, size);
    let matrix = placement(orientation, place).map(|number| format!("{number:.3}")).join(" ");
    let content =
        doc.add_object(Stream::new(Dictionary::new(), format!("q {matrix} cm /Picture Do Q").into()));
    dictionary! {
        "Type" => "Page",
        "MediaBox" => vec![0.into(), 0.into(), page.0.into(), page.1.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Picture" => image } },
        "Contents" => content,
    }
}

struct Place {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// The size of the page, and where the picture goes on it.
fn lay_out((width, height): (f32, f32), size: PageSize) -> ((f32, f32), Place) {
    let page = match size {
        PageSize::A4 if width > height => (A4.1, A4.0),
        PageSize::A4 => A4,
        PageSize::Picture => {
            let scale = POINTS_PER_PIXEL.min(LONGEST_PAGE / width.max(height));
            (width * scale, height * scale)
        }
    };
    let scale = (page.0 / width).min(page.1 / height);
    let (width, height) = (width * scale, height * scale);
    (page, Place { x: (page.0 - width) / 2.0, y: (page.1 - height) / 2.0, width, height })
}

fn is_on_its_side(orientation: Orientation) -> bool {
    use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    matches!(orientation, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)
}

/// The matrix that puts an image at `place`, turned and mirrored the way it should be seen.
fn placement(orientation: Orientation, Place { x, y, width: w, height: h }: Place) -> [f32; 6] {
    match orientation {
        Orientation::NoTransforms => [w, 0.0, 0.0, h, x, y],
        Orientation::FlipHorizontal => [-w, 0.0, 0.0, h, x + w, y],
        Orientation::Rotate180 => [-w, 0.0, 0.0, -h, x + w, y + h],
        Orientation::FlipVertical => [w, 0.0, 0.0, -h, x, y + h],
        Orientation::Rotate90 => [0.0, -h, w, 0.0, x, y + h],
        Orientation::Rotate270 => [0.0, h, -w, 0.0, x + w, y],
        Orientation::Rotate90FlipH => [0.0, -h, -w, 0.0, x + w, y + h],
        Orientation::Rotate270FlipH => [0.0, h, w, 0.0, x, y],
    }
}
