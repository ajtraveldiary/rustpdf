//! Finds out how large each picture is shown, by following what the pages draw.

use std::collections::{HashMap, HashSet};

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::pdf::attributes::inherited_value;
use crate::pdf::objects::{MOST_CONTENT, array_entry, dict_entry, entry, resolve};
use crate::pdf::{PdfError, Progress};

/// Width and height in points, of which there are 72 to an inch.
pub type Size = (f32, f32);

/// How drawing is stretched and turned: the first four numbers of a PDF matrix. Where it goes does not
/// matter here.
type Matrix = [f32; 4];

const UNCHANGED: Matrix = [1.0, 0.0, 0.0, 1.0];
/// Drawings inside drawings. Real files have a few levels.
const MOST_LEVELS: usize = 12;
/// Drawings to follow in one file. A small file can be made to need billions.
const MOST_FOLLOWED: usize = 20_000;
/// For pictures whose size is not known, so that they keep all of their pixels.
const UNKNOWN: Size = (f32::INFINITY, f32::INFINITY);

/// The largest size at which each picture is shown. Pictures used in other ways are not in it.
pub fn picture_sizes(doc: &Document, progress: &Progress) -> Result<HashMap<ObjectId, Size>, PdfError> {
    let mut finder = Finder {
        doc,
        progress,
        sizes: HashMap::new(),
        seen: HashSet::new(),
        drawn: HashSet::new(),
        followed: 0,
    };
    for id in doc.page_iter() {
        let Ok(page) = doc.get_dictionary(id) else { continue };
        let resources = inherited_value(doc, page, b"Resources");
        let resources = resources.as_ref().and_then(|found| resolve(doc, found)?.as_dict().ok());
        let Some(resources) = resources else { continue };
        let unit = entry(doc, page, b"UserUnit").and_then(|unit| unit.as_float().ok()).unwrap_or(1.0);
        let content = doc.get_page_content_with_limit(id, MOST_CONTENT).ok();
        finder.follow(content.as_deref(), resources, [unit, 0.0, 0.0, unit], 0)?;
    }
    finder.keep_what_was_not_followed();
    Ok(finder.sizes)
}

struct Finder<'a> {
    doc: &'a Document,
    progress: &'a Progress,
    sizes: HashMap<ObjectId, Size>,
    /// Drawings followed before, and how they were stretched. The same again adds nothing.
    seen: HashSet<(ObjectId, [u32; 4])>,
    /// Drawings that are on a page, as opposed to in a comment or a pattern.
    drawn: HashSet<ObjectId>,
    followed: usize,
}

impl Finder<'_> {
    fn follow(
        &mut self,
        content: Option<&[u8]>,
        resources: &Dictionary,
        start: Matrix,
        level: usize,
    ) -> Result<(), PdfError> {
        self.progress.check()?;
        let doc = self.doc;
        let Some(drawings) = dict_entry(doc, resources, b"XObject") else { return Ok(()) };
        let Some(content) = content.and_then(|content| Content::decode_strict(content).ok()) else {
            self.keep_all(drawings);
            return Ok(());
        };
        let mut now = start;
        let mut saved = Vec::new();
        for operation in &content.operations {
            match operation.operator.as_str() {
                "q" => saved.push(now),
                "Q" => now = saved.pop().unwrap_or(now),
                "cm" => now = combine(matrix(&operation.operands), now),
                "Do" => {
                    let name = operation.operands.first().and_then(|name| name.as_name().ok());
                    if let Some(drawing) = name.and_then(|name| drawings.get(name).ok()) {
                        self.draw(drawing, resources, now, level)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn draw(
        &mut self,
        drawing: &Object,
        resources: &Dictionary,
        now: Matrix,
        level: usize,
    ) -> Result<(), PdfError> {
        let doc = self.doc;
        let (Ok(id), Some(Object::Stream(stream))) = (drawing.as_reference(), resolve(doc, drawing)) else {
            return Ok(());
        };
        if is_picture(stream) {
            let [a, b, c, d] = now;
            self.add(id, (a.hypot(b), c.hypot(d)));
            return Ok(());
        }
        let now = combine(matrix(&array_entry(doc, &stream.dict, b"Matrix")), now);
        let own_resources = dict_entry(doc, &stream.dict, b"Resources");
        if own_resources.is_some() && !self.seen.insert((id, now.map(f32::to_bits))) {
            return Ok(());
        }
        // Without resources of its own, it uses those of the page.
        let resources = own_resources.unwrap_or(resources);
        if level >= MOST_LEVELS || self.followed >= MOST_FOLLOWED {
            if let Some(drawings) = dict_entry(doc, resources, b"XObject") {
                self.keep_all(drawings);
            }
            return Ok(());
        }
        self.followed += 1;
        self.drawn.insert(id);
        let content = stream.get_plain_content_with_limit(MOST_CONTENT).ok();
        self.follow(content.as_deref(), resources, now, level + 1)
    }

    /// Comments, patterns and fonts can show a picture too, and larger than any page does.
    fn keep_what_was_not_followed(&mut self) {
        let doc = self.doc;
        for (id, object) in &doc.objects {
            let dict = match object {
                Object::Stream(stream) if !is_picture(stream) && !self.drawn.contains(id) => &stream.dict,
                Object::Dictionary(font) if font.has(b"CharProcs") => font,
                _ => continue,
            };
            let resources = dict_entry(doc, dict, b"Resources");
            if let Some(drawings) = resources.and_then(|resources| dict_entry(doc, resources, b"XObject")) {
                self.keep_all(drawings);
            }
        }
    }

    fn keep_all(&mut self, drawings: &Dictionary) {
        for (_, drawing) in drawings {
            if let Ok(id) = drawing.as_reference() {
                self.add(id, UNKNOWN);
            }
        }
    }

    fn add(&mut self, id: ObjectId, (width, height): Size) {
        let largest = self.sizes.entry(id).or_default();
        *largest = (largest.0.max(width), largest.1.max(height));
    }
}

pub fn is_picture(stream: &Stream) -> bool {
    stream.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|kind| kind == b"Image")
}

fn matrix(numbers: &[Object]) -> Matrix {
    let number = |at: usize| numbers.get(at)?.as_float().ok();
    let read = || Some([number(0)?, number(1)?, number(2)?, number(3)?]);
    read().unwrap_or(UNCHANGED)
}

fn combine([a, b, c, d]: Matrix, [e, f, g, h]: Matrix) -> Matrix {
    [a * e + b * g, a * f + b * h, c * e + d * g, c * f + d * h]
}
