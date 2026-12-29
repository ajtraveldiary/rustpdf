//! Lays invisible text over a scanned page, so that it can be found and copied.

use hayro::hayro_syntax::page::{Page, Rotation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::pdf::attributes::inherited_value;
use crate::pdf::objects::{dict_entry, renumber, resolve};

/// The part of a page that is seen, and how it is turned.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: Rotation,
}

impl View {
    pub fn of(page: &Page) -> Self {
        let seen = page.intersected_crop_box();
        Self { x: seen.x0, y: seen.y0, width: seen.width(), height: seen.height(), rotation: page.rotation() }
    }

    /// The matrix that puts a sheet of `width` by `height`, as the page is seen, onto the page as it is
    /// stored.
    fn placement(&self, width: f64, height: f64) -> [f64; 6] {
        let Self { x, y, width: w, height: h, rotation } = *self;
        match rotation {
            Rotation::None => [w / width, 0.0, 0.0, h / height, x, y],
            Rotation::Horizontal => [0.0, h / width, -w / height, 0.0, x + w, y],
            Rotation::Flipped => [-w / width, 0.0, 0.0, -h / height, x + w, y + h],
            Rotation::FlippedHorizontal => [0.0, -h / width, w / height, 0.0, x, y + h],
        }
    }
}

/// Adds the only page of `text` to a page of `doc`. `None` if either of them is not as it should be.
pub fn add_text(doc: &mut Document, page_id: ObjectId, view: &View, mut text: Document) -> Option<()> {
    renumber(&mut text, doc.max_id + 1);
    let text_page = text.page_iter().next()?;
    let sheet = text.get_dictionary(text_page).ok()?;
    let edges = inherited_value(&text, sheet, b"MediaBox")?;
    let edges = resolve(&text, &edges)?.as_array().ok()?;
    let side =
        |low: usize| Some(f64::from(edges.get(low + 2)?.as_float().ok()? - edges.get(low)?.as_float().ok()?));
    let (width, height) = (side(0)?, side(1)?);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let drawing = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => edges.clone(),
        "Resources" => inherited_value(&text, sheet, b"Resources")?,
    };
    let drawing = Stream::new(drawing, text.get_page_content(text_page));

    let page = doc.get_dictionary(page_id).ok()?;
    let mut resources = inherited_value(doc, page, b"Resources")
        .and_then(|found| resolve(doc, &found)?.as_dict().ok().cloned())
        .unwrap_or_default();
    let mut drawings = dict_entry(doc, &resources, b"XObject").cloned().unwrap_or_default();
    let mut contents = match page.get(b"Contents") {
        Ok(contents) => match resolve(doc, contents) {
            Some(Object::Array(parts)) => parts.clone(),
            Some(_) => vec![contents.clone()],
            None => Vec::new(),
        },
        Err(_) => Vec::new(),
    };

    doc.max_id = text.max_id;
    doc.objects.append(&mut text.objects);
    let drawing = doc.add_object(drawing);
    let name = format!("ReadText{}", drawing.0);
    let matrix = view.placement(width, height).map(|number| format!("{number:.5}")).join(" ");
    // It goes first, where nothing the page does can move it. Being invisible, it needs no place on top.
    let draw = Stream::new(Dictionary::new(), format!("q {matrix} cm /{name} Do Q\n").into_bytes());
    contents.insert(0, doc.add_object(draw).into());
    drawings.set(name, drawing);
    resources.set("XObject", drawings);
    let page = doc.get_dictionary_mut(page_id).ok()?;
    page.set("Resources", resources);
    page.set("Contents", contents);
    Some(())
}
