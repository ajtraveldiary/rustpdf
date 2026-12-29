mod common;

use std::fs;
use std::path::PathBuf;

use common::{TestPdf, array_at, destination_page, dict_at, page_dict, page_text, resolve};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use tempfile::TempDir;
use toolkit::tools::merge_pdf::{IfTaken, MergeError, MergeReport, merge_files};

struct Workspace {
    dir: TempDir,
}

impl Workspace {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }

    fn save(&self, name: &str, mut pdf: TestPdf) -> PathBuf {
        pdf.save(self.dir.path(), name)
    }

    fn output(&self) -> PathBuf {
        self.dir.path().join("merged.pdf")
    }

    fn merge(&self, inputs: &[PathBuf]) -> (Document, MergeReport) {
        let report = merge_files(inputs, &self.output(), IfTaken::Refuse).unwrap();
        (Document::load(self.output()).unwrap(), report)
    }
}

// ---- Text layer and page contents ----

#[test]
fn keeps_the_text_of_every_page_in_order() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", TestPdf::with_pages(&["Alpha one", "Alpha two"]));
    let b = ws.save("b.pdf", TestPdf::with_pages(&["Beta one"]));
    let c = ws.save("c.pdf", TestPdf::with_pages(&["Gamma one", "Gamma two"]));

    let (merged, report) = ws.merge(&[c, a, b]);

    let texts: Vec<String> = (1..=5).map(|page| page_text(&merged, page)).collect();
    assert_eq!(texts, ["Gamma one", "Gamma two", "Alpha one", "Alpha two", "Beta one"]);
    assert_eq!(report.page_count, 5);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn keeps_page_content_streams_byte_for_byte() {
    let ws = Workspace::new();
    let mut pdf = TestPdf::with_pages(&["Same bytes"]);
    pdf.doc.compress();
    let content_id = pdf.doc.get_page_contents(pdf.pages[0])[0];
    let original = pdf.doc.get_object(content_id).unwrap().as_stream().unwrap().content.clone();
    let a = ws.save("a.pdf", pdf);
    let b = ws.save("b.pdf", TestPdf::with_pages(&["Other"]));

    let (merged, _) = ws.merge(&[b, a]);

    let merged_id = merged.get_page_contents(merged.get_pages()[&2])[0];
    assert_eq!(merged.get_object(merged_id).unwrap().as_stream().unwrap().content, original);
}

#[test]
fn keeps_hidden_ocr_text_and_the_scanned_image() {
    let ws = Workspace::new();
    let mut scan = TestPdf::with_pages(&["placeholder"]);
    let pixels = vec![7u8, 8, 9];
    let image = scan.doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        },
        pixels.clone(),
    ));
    let font = scan.doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let ocr = b"q 595 0 0 842 0 0 cm /Im1 Do Q BT 3 Tr /F1 12 Tf 72 700 Td (Scanned words) Tj ET";
    let content = scan.doc.add_object(Stream::new(Dictionary::new(), ocr.to_vec()));
    let page = scan.page_mut(0);
    page.set("Contents", content);
    page.set(
        "Resources",
        dictionary! {
            "XObject" => dictionary! { "Im1" => image }, "Font" => dictionary! { "F1" => font },
        },
    );
    let a = ws.save("a.pdf", TestPdf::with_pages(&["Cover"]));
    let b = ws.save("scan.pdf", scan);

    let (merged, _) = ws.merge(&[a, b]);

    assert_eq!(page_text(&merged, 2), "Scanned words");
    let content = merged.get_page_content(merged.get_pages()[&2]);
    assert!(content.windows(4).any(|bytes| bytes == b"3 Tr"));
    let resources = dict_at(&merged, page_dict(&merged, 2), "Resources");
    let image = dict_at(&merged, resources, "XObject").get(b"Im1").unwrap();
    assert_eq!(resolve(&merged, image).as_stream().unwrap().content, pixels);
}

#[test]
fn keeps_each_files_inherited_page_size_and_rotation() {
    let ws = Workspace::new();
    let mut wide = TestPdf::with_pages(&["Wide"]);
    let root = wide.pages_root;
    let root = wide.doc.get_dictionary_mut(root).unwrap();
    root.set("MediaBox", vec![0.into(), 0.into(), 1000.into(), 500.into()]);
    root.set("Rotate", 90);
    let a = ws.save("a.pdf", TestPdf::with_pages(&["Tall"]));
    let b = ws.save("b.pdf", wide);

    let (merged, _) = ws.merge(&[a, b]);

    let width = |page| array_at(&merged, page_dict(&merged, page), "MediaBox")[2].as_i64().unwrap();
    assert_eq!((width(1), width(2)), (595, 1000));
    assert!(page_dict(&merged, 1).get(b"Rotate").is_err());
    assert_eq!(page_dict(&merged, 2).get(b"Rotate").unwrap().as_i64().unwrap(), 90);
}

#[test]
fn a_broken_reference_never_picks_up_another_files_content() {
    let ws = Workspace::new();
    let mut broken = TestPdf::with_pages(&["Broken"]);
    // Object 2 does not exist here, but the other file does have an object 2.
    broken.page_mut(0).set("Thumb", Object::Reference((2, 7)));
    broken.page_mut(0).set("Metadata", Object::Reference((900, 0)));
    let a = ws.save("a.pdf", TestPdf::with_pages(&["Fine", "Fine", "Fine"]));
    let b = ws.save("b.pdf", broken);

    let (merged, _) = ws.merge(&[a, b]);

    for key in ["Thumb", "Metadata"] {
        let value = page_dict(&merged, 4).get(key.as_bytes()).ok();
        assert!(value.is_none_or(Object::is_null), "{key} became {value:?}");
    }
}

// ---- Links, comments and forms ----

fn with_named_link(texts: &[&str], target: usize) -> TestPdf {
    let mut pdf = TestPdf::with_pages(texts);
    let destination = vec![pdf.pages[target].into(), "Fit".into()];
    pdf.catalog_mut().set(
        "Names",
        dictionary! { "Dests" => dictionary! {
            "Names" => vec![Object::string_literal("section.1"), Object::Array(destination)],
        } },
    );
    let rect: Vec<Object> = vec![0.into(), 0.into(), 50.into(), 20.into()];
    let link = pdf.doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "Rect" => rect.clone(),
        "Dest" => Object::string_literal("section.1"),
    });
    let action = pdf.doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "Rect" => rect.clone(),
        "A" => dictionary! { "S" => "GoTo", "D" => Object::string_literal("section.1") },
    });
    let note = pdf.doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Text", "Rect" => rect,
        "Contents" => Object::string_literal("Check this"),
    });
    pdf.page_mut(0).set("Annots", vec![link.into(), action.into(), note.into()]);
    pdf
}

#[test]
fn links_with_the_same_name_still_go_to_their_own_files_page() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", with_named_link(&["A1", "A2"], 1));
    let b = ws.save("b.pdf", with_named_link(&["B1", "B2", "B3"], 2));

    let (merged, _) = ws.merge(&[a, b]);

    for (page, expected) in [(1, 2), (3, 5)] {
        let annots = array_at(&merged, page_dict(&merged, page), "Annots");
        let link = resolve(&merged, &annots[0]).as_dict().unwrap();
        assert_eq!(destination_page(&merged, link.get(b"Dest").unwrap()), expected);
        let action = dict_at(&merged, resolve(&merged, &annots[1]).as_dict().unwrap(), "A");
        assert_eq!(destination_page(&merged, action.get(b"D").unwrap()), expected);
        let note = resolve(&merged, &annots[2]).as_dict().unwrap();
        assert_eq!(note.get(b"Contents").unwrap().as_str().unwrap(), b"Check this");
    }
}

#[test]
fn a_link_whose_name_is_stored_separately_still_works() {
    let ws = Workspace::new();
    let mut pdf = with_named_link(&["B1", "B2"], 1);
    let name = pdf.doc.add_object(Object::string_literal("section.1"));
    let annots = pdf.page_mut(0).get(b"Annots").unwrap().as_array().unwrap().clone();
    let link = annots[0].as_reference().unwrap();
    pdf.doc.get_dictionary_mut(link).unwrap().set("Dest", name);
    let a = ws.save("a.pdf", TestPdf::with_pages(&["A1"]));
    let b = ws.save("b.pdf", pdf);

    let (merged, _) = ws.merge(&[a, b]);

    let annots = array_at(&merged, page_dict(&merged, 2), "Annots");
    let link = resolve(&merged, &annots[0]).as_dict().unwrap();
    assert_eq!(destination_page(&merged, link.get(b"Dest").unwrap()), 3);
}

fn with_field(field_type: &str, name: &str, value: Object, base_font: &str) -> TestPdf {
    let mut pdf = TestPdf::with_pages(&["Form"]);
    let font = pdf.doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base_font,
    });
    let page = pdf.pages[0];
    let field = pdf.doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => field_type, "P" => page,
        "T" => Object::string_literal(name), "V" => value,
        "Rect" => vec![0.into(), 0.into(), 100.into(), 20.into()],
    });
    pdf.page_mut(0).set("Annots", vec![field.into()]);
    pdf.catalog_mut().set(
        "AcroForm",
        dictionary! {
            "Fields" => vec![field.into()],
            "DA" => Object::string_literal("/Helv 12 Tf 0 g"),
            "DR" => dictionary! { "Font" => dictionary! { "Helv" => font } },
        },
    );
    pdf
}

#[test]
fn form_fields_with_the_same_name_keep_their_own_value_and_font() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", with_field("Tx", "name", Object::string_literal("Asha"), "Helvetica"));
    let b = ws.save("b.pdf", with_field("Tx", "name", Object::string_literal("Ben"), "Courier"));

    let (merged, report) = ws.merge(&[a, b]);

    let form = dict_at(&merged, merged.catalog().unwrap(), "AcroForm");
    let fonts = dict_at(&merged, dict_at(&merged, form, "DR"), "Font");
    let fields: Vec<(String, String, String)> = array_at(&merged, form, "Fields")
        .iter()
        .map(|field| {
            let field = resolve(&merged, field).as_dict().unwrap();
            let text =
                |key: &[u8]| String::from_utf8(field.get(key).unwrap().as_str().unwrap().to_vec()).unwrap();
            let appearance = text(b"DA");
            let font = appearance.split_whitespace().next().unwrap().trim_start_matches('/');
            let base = dict_at(&merged, fonts, font).get(b"BaseFont").unwrap().as_name().unwrap();
            (text(b"T"), text(b"V"), String::from_utf8(base.to_vec()).unwrap())
        })
        .collect();
    let expected = [("name", "Asha", "Helvetica"), ("name_2", "Ben", "Courier")];
    let expected = expected.map(|(t, v, f)| (t.to_string(), v.to_string(), f.to_string()));
    assert_eq!(fields, expected);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn warns_that_a_signature_is_no_longer_valid() {
    let ws = Workspace::new();
    let signature = Object::Dictionary(dictionary! { "Type" => "Sig" });
    let a = ws.save("signed.pdf", with_field("Sig", "sig", signature, "Helvetica"));
    let b = ws.save("b.pdf", TestPdf::with_pages(&["B"]));

    let (_, report) = ws.merge(&[a, b]);

    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("signed.pdf"));
    assert!(report.warnings[0].contains("signature"));
}

// ---- Bookmarks and layers ----

#[test]
fn groups_bookmarks_under_each_files_name() {
    let ws = Workspace::new();
    let mut a = TestPdf::with_pages(&["A1", "A2"]);
    let outlines = a.doc.new_object_id();
    let target = a.pages[1];
    let item = a.doc.add_object(dictionary! {
        "Title" => Object::string_literal("Chapter"), "Parent" => outlines,
        "Dest" => vec![target.into(), "Fit".into()],
    });
    a.doc.objects.insert(
        outlines,
        Object::Dictionary(dictionary! {
            "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1,
        }),
    );
    a.catalog_mut().set("Outlines", outlines);
    let a = ws.save("Report.pdf", a);
    let b = ws.save("Résumé.pdf", TestPdf::with_pages(&["B1"]));

    let (merged, _) = ws.merge(&[a, b]);

    let toc = merged.get_toc().unwrap();
    assert!(toc.errors.is_empty(), "{:?}", toc.errors);
    let entries: Vec<(usize, &str, usize)> =
        toc.toc.iter().map(|item| (item.level, item.title.as_str(), item.page)).collect();
    assert_eq!(entries, [(1, "Report", 1), (2, "Chapter", 2), (1, "Résumé", 3)]);
}

#[test]
fn hidden_layers_stay_hidden() {
    let ws = Workspace::new();
    let with_layer = |name: &str, hidden: bool| {
        let mut pdf = TestPdf::with_pages(&["Layered"]);
        let layer = pdf.doc.add_object(dictionary! {
            "Type" => "OCG", "Name" => Object::string_literal(name),
        });
        let off: Vec<Object> = if hidden { vec![layer.into()] } else { vec![] };
        pdf.catalog_mut().set(
            "OCProperties",
            dictionary! {
                "OCGs" => vec![layer.into()],
                "D" => dictionary! { "Order" => vec![layer.into()], "OFF" => off },
            },
        );
        pdf
    };
    let a = ws.save("a.pdf", with_layer("Shown", false));
    let b = ws.save("b.pdf", with_layer("Draft watermark", true));

    let (merged, _) = ws.merge(&[a, b]);

    let layers = dict_at(&merged, merged.catalog().unwrap(), "OCProperties");
    assert_eq!(array_at(&merged, layers, "OCGs").len(), 2);
    let off = array_at(&merged, dict_at(&merged, layers, "D"), "OFF");
    assert_eq!(off.len(), 1);
    let hidden = resolve(&merged, &off[0]).as_dict().unwrap();
    assert_eq!(hidden.get(b"Name").unwrap().as_str().unwrap(), b"Draft watermark");
}

// ---- Problems the user must hear about ----

/// Garbles one object in a saved PDF, the way a bad download or disk error would.
fn damage_object(path: &PathBuf, id: lopdf::ObjectId) {
    let mut bytes = fs::read(path).unwrap();
    let header = format!("\n{} 0 obj", id.0).into_bytes();
    let start = bytes.windows(header.len()).position(|part| part == header).unwrap();
    bytes[start + header.len() - 3..start + header.len()].copy_from_slice(b"xxx");
    fs::write(path, bytes).unwrap();
}

#[test]
fn warns_when_page_text_is_damaged() {
    let ws = Workspace::new();
    let pdf = TestPdf::with_pages(&["Fine", "Lost"]);
    let content = pdf.doc.get_page_contents(pdf.pages[1])[0];
    let damaged = ws.save("damaged.pdf", pdf);
    damage_object(&damaged, content);
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));

    let (merged, report) = ws.merge(&[good, damaged]);

    assert_eq!(page_text(&merged, 2), "Fine");
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("damaged.pdf") && report.warnings[0].contains("page 2"));
}

#[test]
fn warns_when_a_font_or_image_on_a_page_is_missing() {
    let ws = Workspace::new();
    let mut pdf = TestPdf::with_pages(&["Scan"]);
    let missing = Object::Reference((900, 0));
    pdf.page_mut(0).set("Resources", dictionary! { "XObject" => dictionary! { "Im1" => missing } });
    let damaged = ws.save("damaged.pdf", pdf);
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));

    let (_, report) = ws.merge(&[damaged, good]);

    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("page 1"));
}

#[test]
fn an_empty_page_is_not_reported_as_damaged() {
    let ws = Workspace::new();
    let mut pdf = TestPdf::with_pages(&["Blank"]);
    let empty = pdf.doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
    pdf.page_mut(0).set("Contents", empty);
    let blank = ws.save("blank.pdf", pdf);
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));

    let (_, report) = ws.merge(&[blank, good]);

    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn warns_that_document_scripts_are_left_out() {
    let ws = Workspace::new();
    let mut pdf = TestPdf::with_pages(&["Form"]);
    let script = dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("function total() {}") };
    let names = vec![Object::string_literal("total"), Object::Dictionary(script)];
    pdf.catalog_mut().set("Names", dictionary! { "JavaScript" => dictionary! { "Names" => names } });
    let scripted = ws.save("scripted.pdf", pdf);
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));

    let (_, report) = ws.merge(&[scripted, good]);

    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("scripts"));
}

#[test]
fn names_the_file_that_cannot_be_read() {
    let ws = Workspace::new();
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));
    let bad = ws.dir.path().join("bad.pdf");
    fs::write(&bad, b"this is not a pdf").unwrap();

    let error = merge_files(&[good, bad], &ws.output(), IfTaken::Refuse).unwrap_err();

    assert!(matches!(error, MergeError::Unreadable { .. }), "{error:?}");
    assert!(error.to_string().contains("bad.pdf"));
    assert!(!ws.output().exists());
}

fn encrypted(user_password: &str) -> TestPdf {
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

#[test]
fn names_the_file_that_needs_a_password() {
    let ws = Workspace::new();
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));
    let locked = ws.save("locked.pdf", encrypted("letmein"));

    let error = merge_files(&[good, locked], &ws.output(), IfTaken::Refuse).unwrap_err();

    assert!(matches!(error, MergeError::PasswordRequired { .. }), "{error:?}");
    assert!(error.to_string().contains("locked.pdf"));
}

#[test]
fn merges_a_restricted_file_that_opens_without_a_password_and_says_so() {
    let ws = Workspace::new();
    let good = ws.save("good.pdf", TestPdf::with_pages(&["Good"]));
    let restricted = ws.save("restricted.pdf", encrypted(""));

    let (merged, report) = ws.merge(&[good, restricted]);

    assert_eq!(page_text(&merged, 2), "Secret");
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("restricted.pdf"));
}

#[test]
fn an_existing_file_is_only_replaced_on_request() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", TestPdf::with_pages(&["A"]));
    let b = ws.save("b.pdf", TestPdf::with_pages(&["B"]));
    fs::write(ws.output(), "mine").unwrap();

    let inputs = [a, b];
    let error = merge_files(&inputs, &ws.output(), IfTaken::Refuse).unwrap_err();
    assert!(matches!(error, MergeError::NameTaken { .. }), "{error}");
    assert_eq!(fs::read(ws.output()).unwrap(), b"mine");

    merge_files(&inputs, &ws.output(), IfTaken::Replace).unwrap();
    assert_eq!(Document::load(ws.output()).unwrap().get_pages().len(), 2);
}

#[test]
fn refuses_to_write_over_one_of_the_inputs() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", TestPdf::with_pages(&["A"]));
    let b = ws.save("b.pdf", TestPdf::with_pages(&["B"]));
    let before = fs::read(&a).unwrap();

    let error = merge_files(&[a.clone(), b], &a, IfTaken::Replace).unwrap_err();

    assert!(matches!(error, MergeError::OutputIsInput { .. }), "{error:?}");
    assert_eq!(fs::read(&a).unwrap(), before);
}

#[test]
fn needs_at_least_two_files() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", TestPdf::with_pages(&["A"]));

    assert!(matches!(merge_files(&[a], &ws.output(), IfTaken::Refuse), Err(MergeError::TooFewFiles)));
}

#[test]
fn the_same_file_can_be_added_twice() {
    let ws = Workspace::new();
    let a = ws.save("a.pdf", TestPdf::with_pages(&["Again"]));

    let (merged, report) = ws.merge(&[a.clone(), a]);

    assert_eq!(report.page_count, 2);
    assert_eq!((page_text(&merged, 1), page_text(&merged, 2)), ("Again".into(), "Again".into()));
}
