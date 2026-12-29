//! Joins several PDFs into one.

use std::path::{Path, PathBuf};

use lopdf::{Document, Object, ObjectId, dictionary};

use super::forms::FormMerger;
use super::layers::LayerMerger;
use super::outlines::OutlineMerger;
use crate::pdf::objects::renumber;
use crate::pdf::source::{Source, add_loss_warnings};
use crate::pdf::{IfTaken, PdfError, check_output_is_not_an_input, save_pdf};

const PAGES_ID: ObjectId = (1, 0);
const CATALOG_ID: ObjectId = (2, 0);
const OUTLINES_ID: ObjectId = (3, 0);
const LAST_RESERVED_ID: u32 = 3;

#[derive(Debug)]
pub struct MergeReport {
    pub page_count: usize,
    /// Things the user should know about that did not stop the merge.
    pub warnings: Vec<String>,
}

/// Joins `inputs`, in order, into a new PDF at `output`. The inputs are never changed, and
/// `output` is only written once the whole merge has worked.
pub fn merge_files(inputs: &[PathBuf], output: &Path, if_taken: IfTaken) -> Result<MergeReport, PdfError> {
    if inputs.len() < 2 {
        return Err(PdfError::TooFewFiles);
    }
    check_output_is_not_an_input(inputs, output)?;

    let mut warnings = Vec::new();
    let mut merger = Merger::new();
    for path in inputs {
        let source = Source::open(path, &mut warnings)?;
        add_loss_warnings(&source.doc, &source.file, &mut warnings);
        merger.add(source, &mut warnings);
    }
    let page_count = merger.pages.len();
    let mut merged = merger.finish();
    save_pdf(&mut merged, output, if_taken)?;
    Ok(MergeReport { page_count, warnings })
}

struct Merger {
    doc: Document,
    pages: Vec<Object>,
    forms: FormMerger,
    layers: LayerMerger,
    outlines: OutlineMerger,
}

impl Merger {
    fn new() -> Self {
        let mut doc = Document::with_version("1.5");
        doc.max_id = LAST_RESERVED_ID;
        Self {
            doc,
            pages: Vec::new(),
            forms: FormMerger::default(),
            layers: LayerMerger::default(),
            outlines: OutlineMerger::new(OUTLINES_ID),
        }
    }

    fn add(&mut self, source: Source, warnings: &mut Vec<String>) {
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
        self.pages.extend(pages.into_iter().map(Object::Reference));
    }

    fn finish(self) -> Document {
        let mut doc = self.doc;
        self.outlines.finish(&mut doc);
        let mut catalog = dictionary! {
            "Type" => "Catalog",
            "Pages" => PAGES_ID,
            "Outlines" => OUTLINES_ID,
            "PageMode" => "UseOutlines",
        };
        if let Some(form) = self.forms.finish() {
            catalog.set("AcroForm", form);
        }
        if let Some(layers) = self.layers.finish() {
            catalog.set("OCProperties", layers);
        }
        let pages = dictionary! {
            "Type" => "Pages", "Count" => self.pages.len() as i64, "Kids" => self.pages,
        };
        doc.objects.insert(PAGES_ID, Object::Dictionary(pages));
        doc.objects.insert(CATALOG_ID, Object::Dictionary(catalog));
        doc.trailer.set("Root", CATALOG_ID);
        doc.prune_objects();
        doc
    }
}
