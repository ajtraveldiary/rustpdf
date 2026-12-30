//! Brings pages of several files together in one PDF, with their forms, layers and bookmarks.

mod forms;
mod layers;
mod outlines;

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};

use self::forms::FormMerger;
use self::layers::LayerMerger;
use self::outlines::OutlineMerger;
use super::objects::renumber;
use super::source::Source;

const PAGES_ID: ObjectId = (1, 0);
const CATALOG_ID: ObjectId = (2, 0);
const OUTLINES_ID: ObjectId = (3, 0);
const LAST_RESERVED_ID: u32 = 3;

pub struct Merger {
    doc: Document,
    forms: FormMerger,
    layers: LayerMerger,
    outlines: OutlineMerger,
}

impl Merger {
    pub fn new() -> Self {
        let mut doc = Document::with_version("1.5");
        doc.max_id = LAST_RESERVED_ID;
        Self {
            doc,
            forms: FormMerger::default(),
            layers: LayerMerger::default(),
            outlines: OutlineMerger::new(OUTLINES_ID),
        }
    }

    /// Takes in a whole file. Returns its pages, in order, for [`Merger::finish`].
    pub fn add(&mut self, source: Source, warnings: &mut Vec<String>) -> Vec<ObjectId> {
        let Source { file, title, doc: mut source } = source;
        renumber(&mut source, self.doc.max_id + 1);
        let catalog = source.catalog().cloned().unwrap_or_default();
        let pages: Vec<ObjectId> = source.page_iter().collect();

        let version = catalog.get(b"Version").and_then(Object::as_name).unwrap_or_default();
        let version = String::from_utf8_lossy(version).into_owned().max(source.version);
        if version > self.doc.version {
            self.doc.version = version;
        }
        self.doc.max_id = source.max_id;
        self.doc.objects.append(&mut source.objects);

        for page in &pages {
            if let Ok(page) = self.doc.get_dictionary_mut(*page) {
                page.set("Parent", PAGES_ID);
                // This numbers the page in its file's accessibility tree, which is not kept.
                page.remove(b"StructParents");
            }
        }
        self.forms.add(&mut self.doc, &catalog, &file, warnings);
        self.layers.add(&self.doc, &catalog);
        if let Some(first_page) = pages.first() {
            self.outlines.add(&mut self.doc, &catalog, &title, *first_page);
        }
        pages
    }

    /// Adds something that a page of [`Merger::add_page`] needs.
    pub fn add_object(&mut self, object: impl Into<Object>) -> ObjectId {
        self.doc.add_object(object)
    }

    /// Adds a page that comes from no file.
    pub fn add_page(&mut self, mut page: Dictionary) -> ObjectId {
        page.set("Parent", PAGES_ID);
        self.doc.add_object(page)
    }

    /// The new PDF, with `pages` in the order given.
    pub fn finish(self, pages: Vec<ObjectId>) -> Document {
        let mut doc = self.doc;
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => PAGES_ID };
        if self.outlines.finish(&mut doc) {
            catalog.set("Outlines", OUTLINES_ID);
            catalog.set("PageMode", "UseOutlines");
        }
        if let Some(form) = self.forms.finish() {
            catalog.set("AcroForm", form);
        }
        if let Some(layers) = self.layers.finish() {
            catalog.set("OCProperties", layers);
        }
        let kids: Vec<Object> = pages.into_iter().map(Object::Reference).collect();
        let pages = dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids };
        doc.objects.insert(PAGES_ID, Object::Dictionary(pages));
        doc.objects.insert(CATALOG_ID, Object::Dictionary(catalog));
        doc.trailer.set("Root", CATALOG_ID);
        doc.prune_objects();
        doc
    }
}
