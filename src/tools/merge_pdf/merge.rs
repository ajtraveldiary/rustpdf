use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use lopdf::{Document, Object, ObjectId, dictionary};
use tempfile::NamedTempFile;
use thiserror::Error;

use super::files::file_name;
use super::forms::FormMerger;
use super::layers::LayerMerger;
use super::objects::renumber;
use super::outlines::OutlineMerger;
use super::source::Source;

const PAGES_ID: ObjectId = (1, 0);
const CATALOG_ID: ObjectId = (2, 0);
const OUTLINES_ID: ObjectId = (3, 0);
const LAST_RESERVED_ID: u32 = 3;

#[derive(Debug, Error)]
pub enum MergeError {
    #[error("Add at least two PDFs to merge.")]
    TooFewFiles,
    #[error("{file} is one of the PDFs being merged. Save the result under another name.")]
    OutputIsInput { file: String },
    #[error("{file} needs a password. Remove the password first, then add it again.")]
    PasswordRequired { file: String },
    #[error("{file} could not be read as a PDF: {source}")]
    Unreadable { file: String, source: lopdf::Error },
    #[error("{file} has no pages.")]
    NoPages { file: String },
    #[error(
        "Another {file} was put in this folder, and it was left alone. Merge again to choose what to do."
    )]
    NameTaken { file: String },
    #[error("Could not save {}: {source}", path.display())]
    Save { path: PathBuf, source: io::Error },
}

/// What to do with a file that already has the name of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfTaken {
    Refuse,
    Replace,
}

#[derive(Debug)]
pub struct MergeReport {
    pub page_count: usize,
    /// Things the user should know about that did not stop the merge.
    pub warnings: Vec<String>,
}

/// Joins `inputs`, in order, into a new PDF at `output`. The inputs are never changed, and
/// `output` is only written once the whole merge has worked.
pub fn merge_files(inputs: &[PathBuf], output: &Path, if_taken: IfTaken) -> Result<MergeReport, MergeError> {
    if inputs.len() < 2 {
        return Err(MergeError::TooFewFiles);
    }
    check_output_is_not_an_input(inputs, output)?;

    let mut warnings = Vec::new();
    let mut merger = Merger::new();
    for path in inputs {
        merger.add(Source::open(path, &mut warnings)?, &mut warnings);
    }
    let page_count = merger.pages.len();
    let mut merged = merger.finish();
    save(&mut merged, output, if_taken).map_err(|source| match source.kind() {
        io::ErrorKind::AlreadyExists => MergeError::NameTaken { file: file_name(output) },
        _ => MergeError::Save { path: output.to_path_buf(), source },
    })?;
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

fn check_output_is_not_an_input(inputs: &[PathBuf], output: &Path) -> Result<(), MergeError> {
    // An output that does not exist yet cannot be an input.
    let Ok(output) = fs::canonicalize(output) else {
        return Ok(());
    };
    let is_input = inputs.iter().any(|input| fs::canonicalize(input).is_ok_and(|input| input == output));
    if !is_input {
        return Ok(());
    }
    Err(MergeError::OutputIsInput { file: file_name(&output) })
}

/// Writes to a temporary file first, so a failed save never leaves a broken PDF behind.
fn save(doc: &mut Document, output: &Path, if_taken: IfTaken) -> io::Result<()> {
    let folder = output.parent().filter(|folder| !folder.as_os_str().is_empty());
    let mut file = NamedTempFile::new_in(folder.unwrap_or(Path::new(".")))?;
    let mut writer = BufWriter::new(&mut file);
    doc.save_modern(&mut writer)?;
    writer.flush()?;
    drop(writer);
    // Reach the disk before replacing an older file, so a power cut cannot lose both.
    file.as_file().sync_all()?;
    // The merge may have taken a while, so whether the name is free is only certain here.
    match if_taken {
        IfTaken::Refuse => file.persist_noclobber(output),
        IfTaken::Replace => file.persist(output),
    }
    .map_err(|error| error.error)?;
    Ok(())
}
