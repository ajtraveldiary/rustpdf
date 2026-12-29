//! Builds small PDFs for the tests and reads facts back out of merged ones.

// Each test file is its own crate and uses only some of these.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

/// A PDF under construction whose pages share one inherited font.
pub struct TestPdf {
    pub doc: Document,
    pub pages_root: ObjectId,
    pub pages: Vec<ObjectId>,
}

impl TestPdf {
    pub fn with_pages(texts: &[&str]) -> Self {
        let mut doc = Document::with_version("1.5");
        let pages_root = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
        });
        let pages: Vec<ObjectId> = texts
            .iter()
            .map(|text| {
                let content = format!("BT /F1 24 Tf 72 700 Td ({text}) Tj ET");
                let content = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
                doc.add_object(dictionary! {
                    "Type" => "Page", "Parent" => pages_root, "Contents" => content,
                })
            })
            .collect();
        let kids: Vec<Object> = pages.iter().map(|id| Object::Reference(*id)).collect();
        doc.objects.insert(
            pages_root,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => pages.len() as i64,
                "Kids" => kids,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_root });
        doc.trailer.set("Root", catalog);
        Self { doc, pages_root, pages }
    }

    pub fn page_mut(&mut self, index: usize) -> &mut Dictionary {
        self.doc.get_dictionary_mut(self.pages[index]).unwrap()
    }

    pub fn catalog_mut(&mut self) -> &mut Dictionary {
        self.doc.catalog_mut().unwrap()
    }

    pub fn save(&mut self, dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        self.doc.save(&path).unwrap();
        path
    }
}

pub fn page_text(doc: &Document, page: u32) -> String {
    doc.extract_text(&[page]).unwrap().trim().to_string()
}

pub fn page_dict(doc: &Document, page: u32) -> &Dictionary {
    doc.get_dictionary(doc.get_pages()[&page]).unwrap()
}

/// Follows a reference, or returns the object itself when it is direct.
pub fn resolve<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    doc.dereference(object).unwrap().1
}

pub fn dict_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &str) -> &'a Dictionary {
    resolve(doc, dict.get(key.as_bytes()).unwrap()).as_dict().unwrap()
}

pub fn array_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &str) -> &'a Vec<Object> {
    resolve(doc, dict.get(key.as_bytes()).unwrap()).as_array().unwrap()
}

/// The page number an explicit destination array points to.
pub fn destination_page(doc: &Document, destination: &Object) -> u32 {
    let target = resolve(doc, destination).as_array().unwrap()[0].as_reference().unwrap();
    doc.get_pages().into_iter().find(|(_, id)| *id == target).expect("destination is a page").0
}

/// A PDF with one page and restrictions, which opens with `user_password`.
pub fn encrypted(user_password: &str) -> TestPdf {
    let mut pdf = TestPdf::with_pages(&["Secret"]);
    let id = Object::string_literal("0123456789abcdef");
    pdf.doc.trailer.set("ID", vec![id.clone(), id]);
    let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V2 {
        document: &pdf.doc,
        owner_password: "owner",
        user_password,
        key_length: 128,
        permissions: lopdf::Permissions::PRINTABLE,
    })
    .unwrap();
    pdf.doc.encrypt(&state).unwrap();
    pdf
}
