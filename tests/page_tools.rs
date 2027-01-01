//! Split, organize and unlock real PDFs.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{TestPdf, array_at, destination_page, dict_at, encrypted, page_dict, page_text, resolve};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use tempfile::TempDir;
use toolkit::pdf::{
    Assembled, IfTaken, PageChoice, Part, PdfError, Progress, Turn, assemble, assemble_every,
};
use toolkit::tools::unlock_pdf::remove_password;

fn choose(pages: &[usize]) -> Vec<PageChoice> {
    pages.iter().map(|page| PageChoice { page: *page, turn: Turn::default() }).collect()
}

fn texts(doc: &Document) -> Vec<String> {
    (1..=doc.get_pages().len() as u32).map(|page| page_text(doc, page)).collect()
}

/// Pages of the PDF at place `file`.
fn parts(file: usize, choices: &[PageChoice]) -> Vec<Part> {
    choices.iter().map(|choice| Part::Page { file, choice: *choice }).collect()
}

fn save_pages(
    input: &Path,
    choices: &[PageChoice],
    output: &Path,
    if_taken: IfTaken,
) -> Result<Assembled, PdfError> {
    assemble(&[input.to_path_buf()], &parts(0, choices), output, if_taken, &Progress::default())
}

fn split_every(input: &Path, size: usize, output: &Path, progress: &Progress) -> Result<Assembled, PdfError> {
    assemble_every(&[input.to_path_buf()], &[Part::Whole { file: 0 }], size, output, progress)
}

/// Saves `pdf`, takes `choices` from it and opens the result.
fn take(dir: &TempDir, mut pdf: TestPdf, choices: &[PageChoice]) -> (Document, Vec<String>) {
    let input = pdf.save(dir.path(), "original.pdf");
    let output = dir.path().join("new.pdf");
    let made = save_pages(&input, choices, &output, IfTaken::Refuse).unwrap();
    (Document::load(output).unwrap(), made.warnings)
}

/// Whether `needle` is anywhere in the document, also inside compressed streams.
fn mentions(doc: &Document, needle: &str) -> bool {
    fn within(object: &Object, needle: &[u8]) -> bool {
        let has = |bytes: &[u8]| bytes.windows(needle.len()).any(|part| part == needle);
        match object {
            Object::String(bytes, _) | Object::Name(bytes) => has(bytes),
            Object::Array(items) => items.iter().any(|item| within(item, needle)),
            Object::Dictionary(dict) => dict.iter().any(|(_, value)| within(value, needle)),
            Object::Stream(stream) => {
                has(&stream.get_plain_content().unwrap_or_else(|_| stream.content.clone()))
                    || stream.dict.iter().any(|(_, value)| within(value, needle))
            }
            _ => false,
        }
    }
    doc.objects.values().any(|object| within(object, needle.as_bytes()))
}

// ---- Choosing pages ----

#[test]
fn takes_pages_in_the_order_given() {
    let dir = TempDir::new().unwrap();
    let pdf = TestPdf::with_pages(&["One", "Two", "Three", "Four"]);

    let (new, warnings) = take(&dir, pdf, &choose(&[3, 0, 1]));

    assert_eq!(texts(&new), ["Four", "One", "Two"]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn turning_a_page_adds_to_the_turn_it_had() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["Upright", "Sideways", "Untouched"]);
    pdf.page_mut(1).set("Rotate", 270);
    let right = Turn::default().right();
    let choices = [
        PageChoice { page: 0, turn: right },
        PageChoice { page: 1, turn: right },
        PageChoice { page: 2, turn: Turn::default() },
    ];

    let (new, _) = take(&dir, pdf, &choices);

    let rotation = |page| page_dict(&new, page).get(b"Rotate").and_then(Object::as_i64).ok();
    assert_eq!([rotation(1), rotation(2), rotation(3)], [Some(90), Some(0), None]);
}

#[test]
fn moving_pages_keeps_what_belongs_to_the_document() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["One", "Two"]);
    let info = pdf.doc.add_object(dictionary! { "Title" => Object::string_literal("My title") });
    pdf.doc.trailer.set("Info", info);
    let script = dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("total()") };
    let names = dictionary! { "Names" => vec![Object::string_literal("a"), script.into()] };
    pdf.catalog_mut().set("Names", dictionary! { "JavaScript" => names });
    pdf.catalog_mut().set("PageLabels", dictionary! { "Nums" => vec![0.into()] });

    let (new, warnings) = take(&dir, pdf, &choose(&[1, 0]));

    assert_eq!(texts(&new), ["Two", "One"]);
    assert!(mentions(&new, "total()") && mentions(&new, "My title"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(new.catalog().unwrap().get(b"PageLabels").is_err(), "they would be on the wrong pages");
}

/// Two pages. The second is private, and everything that can mention it does.
fn half_private() -> TestPdf {
    let mut pdf = TestPdf::with_pages(&["Public words", "SECRET words"]);
    let (public, private) = (pdf.pages[0], pdf.pages[1]);
    let to = |page| Object::Array(vec![Object::Reference(page), "Fit".into()]);

    let outlines = pdf.doc.new_object_id();
    let (first, second, nested) = (pdf.doc.new_object_id(), pdf.doc.new_object_id(), pdf.doc.new_object_id());
    let bookmark = |title: &str, page| {
        dictionary! { "Title" => Object::string_literal(title), "Parent" => outlines, "Dest" => to(page) }
    };
    let mut public_mark = bookmark("Public chapter", public);
    public_mark.set("Next", second);
    let mut private_mark = bookmark("SECRET chapter", private);
    private_mark.set("Prev", first);
    private_mark.set("First", nested);
    private_mark.set("Last", nested);
    private_mark.set("Count", 1);
    let mut nested_mark = bookmark("SECRET section", private);
    nested_mark.set("Parent", second);
    pdf.doc.objects.insert(first, public_mark.into());
    pdf.doc.objects.insert(second, private_mark.into());
    pdf.doc.objects.insert(nested, nested_mark.into());
    let root = dictionary! { "Type" => "Outlines", "First" => first, "Last" => second, "Count" => 3 };
    pdf.doc.objects.insert(outlines, root.into());

    let link = |page, note: &str| {
        dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "Contents" => Object::string_literal(note),
            "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()],
            "A" => dictionary! { "S" => "GoTo", "D" => to(page) },
        }
    };
    let to_private = pdf.doc.add_object(link(private, "SECRET link"));
    let to_public = pdf.doc.add_object(link(public, "Public link"));
    let field = |name: &str, value: &str, page| {
        dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "P" => page,
            "T" => Object::string_literal(name), "V" => Object::string_literal(value),
        }
    };
    let public_field = pdf.doc.add_object(field("name", "Public answer", public));
    let private_field = pdf.doc.add_object(field("salary", "SECRET answer", private));
    // One field with a box on each page.
    let shared = pdf.doc.new_object_id();
    let box_on = |page, note: &str| {
        dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "Parent" => shared, "P" => page,
            "TU" => Object::string_literal(note),
        }
    };
    let public_box = pdf.doc.add_object(box_on(public, "Public box"));
    let private_box = pdf.doc.add_object(box_on(private, "SECRET box"));
    let kids: Vec<Object> = vec![public_box.into(), private_box.into()];
    let shared_field = dictionary! { "FT" => "Tx", "T" => Object::string_literal("shared"), "Kids" => kids };
    pdf.doc.objects.insert(shared, shared_field.into());
    let annotations: Vec<Object> =
        vec![to_private.into(), to_public.into(), public_field.into(), public_box.into()];
    pdf.page_mut(0).set("Annots", annotations);
    let annotations: Vec<Object> = vec![private_field.into(), private_box.into()];
    pdf.page_mut(1).set("Annots", annotations);

    let secret = |text: &str| Object::string_literal(text);
    let attachment = pdf.doc.add_object(Stream::new(Dictionary::new(), b"SECRET attachment".to_vec()));
    let xfa = pdf.doc.add_object(Stream::new(Dictionary::new(), b"<v>SECRET answer</v>".to_vec()));
    let element = dictionary! { "S" => "P", "Pg" => private, "ActualText" => secret("SECRET spoken") };
    let element = pdf.doc.add_object(element);
    let files = dictionary! { "Names" => vec![secret("a"), dictionary! { "EF" => attachment }.into()] };
    let scripts =
        dictionary! { "Names" => vec![secret("a"), dictionary! { "JS" => secret("SECRET()") }.into()] };
    let catalog = pdf.catalog_mut();
    catalog.set("Outlines", outlines);
    catalog.set("StructTreeRoot", dictionary! { "K" => element });
    catalog.set("Names", dictionary! { "EmbeddedFiles" => files, "JavaScript" => scripts });
    catalog.set("OpenAction", to(private));
    let fields: Vec<Object> = vec![public_field.into(), private_field.into(), shared.into()];
    let order: Vec<Object> = vec![private_field.into(), public_field.into()];
    catalog.set("AcroForm", dictionary! { "Fields" => fields, "CO" => order, "XFA" => xfa });
    pdf
}

#[test]
fn nothing_of_a_page_that_was_left_out_stays_in_the_file() {
    let dir = TempDir::new().unwrap();

    let (new, warnings) = take(&dir, half_private(), &choose(&[0]));

    assert_eq!(texts(&new), ["Public words"]);
    assert!(!mentions(&new, "SECRET"));
    assert_eq!(warnings.len(), 2, "scripts and attachments: {warnings:?}");
}

#[test]
fn what_leads_to_the_chosen_pages_still_works() {
    let dir = TempDir::new().unwrap();

    let (new, _) = take(&dir, half_private(), &choose(&[0]));

    let catalog = new.catalog().unwrap();
    let outlines = dict_at(&new, catalog, "Outlines");
    let bookmark = dict_at(&new, outlines, "First");
    assert_eq!(destination_page(&new, bookmark.get(b"Dest").unwrap()), 1);
    assert!(bookmark.get(b"Next").is_err());
    assert_eq!(outlines.get(b"First").unwrap(), outlines.get(b"Last").unwrap());

    let form = dict_at(&new, catalog, "AcroForm");
    let fields = array_at(&new, form, "Fields");
    assert_eq!(fields.len(), 2);
    let shared = resolve(&new, &fields[1]).as_dict().unwrap();
    assert_eq!(array_at(&new, shared, "Kids").len(), 1);
    assert_eq!(array_at(&new, form, "CO").len(), 1);
    assert_eq!(array_at(&new, page_dict(&new, 1), "Annots").len(), 3, "all but the link that leads nowhere");
}

#[test]
fn keeps_everything_when_no_page_is_left_out() {
    let dir = TempDir::new().unwrap();

    let (new, warnings) = take(&dir, half_private(), &choose(&[1, 0]));

    for kept in ["SECRET chapter", "SECRET section", "SECRET answer", "SECRET()", "SECRET attachment"] {
        assert!(mentions(&new, kept), "{kept}");
    }
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_original_is_never_replaced() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["One", "Two"]).save(dir.path(), "original.pdf");
    let before = fs::read(&input).unwrap();

    let error = save_pages(&input, &choose(&[0]), &input, IfTaken::Replace).unwrap_err();
    assert!(matches!(error, PdfError::OutputIsInput { .. }), "{error}");
    let error = remove_password(&input, "", &input, IfTaken::Replace).unwrap_err();
    assert!(matches!(error, PdfError::OutputIsInput { .. }), "{error}");
    let error = save_pages(&input, &[], &dir.path().join("new.pdf"), IfTaken::Refuse).unwrap_err();
    assert!(matches!(error, PdfError::NoPagesChosen), "{error}");

    assert_eq!(fs::read(&input).unwrap(), before);
}

// ---- Equal parts ----

#[test]
fn splits_into_parts_with_the_rest_in_the_last() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["One", "Two", "Three", "Four", "Five"]).save(dir.path(), "report.pdf");
    let output = dir.path().join("parts");

    let report = split_every(&input, 2, &output, &Progress::default()).unwrap();

    assert_eq!((report.file_count, report.page_count), (3, 5));
    let part = |name: &str| texts(&Document::load(output.join(name)).unwrap());
    assert_eq!(part("report, pages 1-2.pdf"), ["One", "Two"]);
    assert_eq!(part("report, pages 3-4.pdf"), ["Three", "Four"]);
    assert_eq!(part("report, page 5.pdf"), ["Five"]);
    assert_eq!(fs::read_dir(&output).unwrap().count(), 3);
}

#[test]
fn a_split_that_was_stopped_leaves_nothing_behind() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["One", "Two"]).save(dir.path(), "report.pdf");
    let output = dir.path().join("parts");
    let progress = Progress::default();
    progress.cancel();

    let error = split_every(&input, 1, &output, &progress).unwrap_err();

    assert!(matches!(error, PdfError::Cancelled), "{error}");
    assert!(!output.exists());
}

#[test]
fn equal_parts_can_run_from_one_pdf_into_the_next() {
    let dir = TempDir::new().unwrap();
    let files = [
        TestPdf::with_pages(&["A1", "A2", "A3"]).save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    let output = dir.path().join("mixed");
    let order = [parts(0, &choose(&[2, 0])), vec![Part::Whole { file: 1 }], parts(0, &choose(&[1]))].concat();

    let made = assemble_every(&files, &order, 2, &output, &Progress::default()).unwrap();

    assert_eq!((made.file_count, made.page_count), (3, 5));
    let part = |name: &str| texts(&Document::load(output.join(name)).unwrap());
    assert_eq!(part("mixed, part 1.pdf"), ["A3", "A1"]);
    assert_eq!(part("mixed, part 2.pdf"), ["B1", "B2"]);
    assert_eq!(part("mixed, part 3.pdf"), ["A2"]);
}

#[test]
fn part_numbers_sort_in_every_program() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["Page"; 11]).save(dir.path(), "report.pdf");
    let output = dir.path().join("report parts");
    let backwards: Vec<usize> = (0..11).rev().collect();

    let order = parts(0, &choose(&backwards));
    assemble_every(&[input], &order, 1, &output, &Progress::default()).unwrap();

    assert!(
        output.join("report parts, part 01.pdf").exists()
            && output.join("report parts, part 11.pdf").exists()
    );
}

#[test]
fn no_part_holds_anything_of_the_pages_in_another() {
    let dir = TempDir::new().unwrap();
    let files = [
        half_private().save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    let output = dir.path().join("parts");
    // The private page is in the second part, and the first one has pages of both files.
    let order =
        [parts(0, &choose(&[0])), parts(1, &choose(&[0])), parts(0, &choose(&[1])), parts(1, &choose(&[1]))];

    let made = assemble_every(&files, &order.concat(), 2, &output, &Progress::default()).unwrap();

    let part = |number: usize| Document::load(output.join(format!("parts, part {number}.pdf"))).unwrap();
    assert!(!mentions(&part(1), "SECRET"));
    assert!(mentions(&part(2), "SECRET answer"));
    let about_attachments = made.warnings.iter().filter(|warning| warning.contains("attached")).count();
    assert_eq!(about_attachments, 1, "said once, not for every part: {:?}", made.warnings);
}

#[test]
fn a_part_that_is_one_of_several_pdfs_has_no_attachments_left() {
    let dir = TempDir::new().unwrap();
    let files = [
        half_private().save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    let output = dir.path().join("parts");
    let whole = [Part::Whole { file: 0 }, Part::Whole { file: 1 }];

    let made = assemble_every(&files, &whole, 2, &output, &Progress::default()).unwrap();

    assert!(made.warnings.iter().any(|warning| warning.contains("attached")), "{:?}", made.warnings);
    let first = Document::load(output.join("parts, part 1.pdf")).unwrap();
    assert_eq!(first.get_pages().len(), 2);
    assert!(!mentions(&first, "SECRET attachment"), "the warning says that it is gone");
}

#[test]
fn nothing_of_a_page_left_out_stays_when_pdfs_are_mixed() {
    let dir = TempDir::new().unwrap();
    let files = [
        half_private().save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    let output = dir.path().join("mixed.pdf");
    let order = [parts(1, &choose(&[1])), parts(0, &choose(&[0])), parts(1, &choose(&[0]))].concat();

    assemble(&files, &order, &output, IfTaken::Refuse, &Progress::default()).unwrap();

    let doc = Document::load(output).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
    assert_eq!([page_text(&doc, 1), page_text(&doc, 3)], ["B2", "B1"]);
    assert!(!mentions(&doc, "SECRET"));
}

#[test]
fn a_page_that_is_not_there_any_more_stops_the_work() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["One"]).save(dir.path(), "report.pdf");
    let output = dir.path().join("new.pdf");

    let error = save_pages(&input, &choose(&[1]), &output, IfTaken::Refuse).unwrap_err();

    assert!(matches!(error, PdfError::PagesDiffer { .. }), "{error}");
    assert!(!output.exists());
}

// ---- Passwords ----

fn unlock(dir: &TempDir, mut pdf: TestPdf, password: &str) -> Result<PathBuf, PdfError> {
    let input = pdf.save(dir.path(), "locked.pdf");
    let output = dir.path().join("unlocked.pdf");
    remove_password(&input, password, &output, IfTaken::Refuse).map(|_| output)
}

#[test]
fn removes_a_password_that_is_known() {
    let dir = TempDir::new().unwrap();

    let output = unlock(&dir, encrypted("letmein"), "letmein").unwrap();

    let unlocked = Document::load(output).unwrap();
    assert!(!unlocked.was_encrypted() && !unlocked.trailer.has(b"Encrypt"));
    assert_eq!(texts(&unlocked).len(), 1);
    assert!(!texts(&unlocked)[0].is_empty());
}

#[test]
fn removes_restrictions_from_a_pdf_that_opens_without_a_password() {
    let dir = TempDir::new().unwrap();

    let output = unlock(&dir, encrypted(""), "").unwrap();

    assert!(!Document::load(output).unwrap().was_encrypted());
}

#[test]
fn a_wrong_password_saves_nothing() {
    let dir = TempDir::new().unwrap();

    for wrong in ["", "LETMEIN", "nope"] {
        let error = unlock(&dir, encrypted("letmein"), wrong).unwrap_err();
        assert!(matches!(error, PdfError::WrongPassword { .. }), "{wrong:?}: {error}");
        assert!(!error.to_string().contains(wrong) || wrong.is_empty(), "a password is never shown");
    }
    assert!(!dir.path().join("unlocked.pdf").exists());
}

#[test]
fn a_pdf_without_a_password_is_not_copied() {
    let dir = TempDir::new().unwrap();

    let error = unlock(&dir, TestPdf::with_pages(&["Open"]), "x").unwrap_err();

    assert!(matches!(error, PdfError::NotProtected { .. }), "{error}");
}

// ---- Less obvious places where a page that was left out can hide ----

/// Saves only the first page and checks that nothing secret came with it.
fn assert_first_page_is_clean(pdf: TestPdf, what: &str) -> Document {
    let dir = TempDir::new().unwrap();
    let (new, _) = take(&dir, pdf, &choose(&[0]));
    assert!(!mentions(&new, "SECRET"), "{what}");
    new
}

fn picture(pdf: &mut TestPdf, pixels: &str) -> lopdf::ObjectId {
    let dict = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1 };
    pdf.doc.add_object(Stream::new(dict, pixels.as_bytes().to_vec()))
}

fn drawing(pdf: &mut TestPdf, content: &str, resources: Option<Object>) -> lopdf::ObjectId {
    let mut dict = dictionary! { "Type" => "XObject", "Subtype" => "Form" };
    if let Some(resources) = resources {
        dict.set("Resources", resources);
    }
    pdf.doc.add_object(Stream::new(dict, content.as_bytes().to_vec()))
}

fn set_content(pdf: &mut TestPdf, page: usize, content: &str) {
    let content = pdf.doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    pdf.page_mut(page).set("Contents", content);
}

#[test]
fn pictures_of_other_pages_are_not_taken_along() {
    let mut pdf = TestPdf::with_pages(&["", ""]);
    let public = picture(&mut pdf, "Public pixels");
    let private = picture(&mut pdf, "SECRET pixels");
    let in_form = picture(&mut pdf, "Public nested");
    let borrowed = picture(&mut pdf, "Public borrowed");
    // One list of pictures for everything, as many programs write it.
    let shared = pdf.doc.new_object_id();
    let borrower = drawing(&mut pdf, "/Borrowed Do", None);
    let form = drawing(&mut pdf, "/In#46orm Do", Some(shared.into()));
    let mask = drawing(&mut pdf, "/Masked Do", Some(shared.into()));
    let masked = picture(&mut pdf, "Public mask");
    let drawings = dictionary! {
        "A" => public, "B" => private, "InForm" => in_form, "Borrowed" => borrowed, "Masked" => masked,
        "Form" => form, "Borrower" => borrower,
    };
    let states = dictionary! { "Soft" => dictionary! { "SMask" => dictionary! { "G" => mask } } };
    pdf.doc.objects.insert(shared, dictionary! { "XObject" => drawings, "ExtGState" => states }.into());
    set_content(&mut pdf, 0, "/Soft gs /A Do/Form Do\n/Borrower Do");
    set_content(&mut pdf, 1, "/B Do");
    for page in 0..2 {
        pdf.page_mut(page).set("Resources", shared);
    }

    let new = assert_first_page_is_clean(pdf, "shared resources");

    for kept in ["Public pixels", "Public nested", "Public borrowed", "Public mask"] {
        assert!(mentions(&new, kept), "{kept}");
    }
}

#[test]
fn the_old_document_does_not_come_back_through_a_reference() {
    let mut pdf = half_private();
    let catalog = pdf.doc.trailer.get(b"Root").unwrap().clone();
    let pages = pdf.pages_root;
    let signature = dictionary! { "Data" => catalog, "Tree" => pages };
    pdf.page_mut(0).set("Custom", signature);
    assert_first_page_is_clean(pdf, "catalog and page tree");

    let mut pdf = half_private();
    let tree = pdf.catalog_mut().get(b"StructTreeRoot").unwrap().clone();
    let element = tree.as_dict().unwrap().get(b"K").unwrap().clone();
    let action = dictionary! { "S" => "GoTo", "SD" => vec![element, "Fit".into()] };
    let link = pdf.doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "A" => action });
    pdf.page_mut(0).set("Annots", vec![link.into()]);
    assert_first_page_is_clean(pdf, "structure tree");

    let mut pdf = TestPdf::with_pages(&["Public", "Other"]);
    let private = dictionary! { "Type" => "Annot", "Contents" => Object::string_literal("SECRET comment") };
    let private = pdf.doc.add_object(private);
    let reply = pdf.doc.add_object(dictionary! { "Type" => "Annot", "IRT" => private });
    pdf.page_mut(0).set("Annots", vec![reply.into()]);
    pdf.page_mut(1).set("Annots", vec![private.into()]);
    assert_first_page_is_clean(pdf, "a comment that was answered");
}

#[test]
fn what_programs_store_about_the_whole_document_is_left_out() {
    let mut pdf = TestPdf::with_pages(&["Public", "Other"]);
    let hidden =
        |pdf: &mut TestPdf| pdf.doc.add_object(Stream::new(Dictionary::new(), b"SECRET thumbnail".to_vec()));
    let (metadata, private, page_private) = (hidden(&mut pdf), hidden(&mut pdf), hidden(&mut pdf));
    let catalog = pdf.catalog_mut();
    catalog.set("Metadata", metadata);
    catalog.set("PieceInfo", dictionary! { "Editor" => private });
    catalog.set("Lang", Object::string_literal("ml-IN"));
    pdf.page_mut(0).set("PieceInfo", dictionary! { "Editor" => page_private });

    let new = assert_first_page_is_clean(pdf, "metadata and private data");

    assert!(mentions(&new, "ml-IN"));
}

#[test]
fn a_heading_of_a_page_that_was_left_out_goes_but_what_is_under_it_stays() {
    let mut pdf = TestPdf::with_pages(&["Public", "Other"]);
    let (public, private) = (pdf.pages[0], pdf.pages[1]);
    let ids: Vec<_> = (0..5).map(|_| pdf.doc.new_object_id()).collect();
    let [root, secret, child, empty, gone] = ids[..] else { unreachable!() };
    let to = |page| Object::Array(vec![Object::Reference(page), "Fit".into()]);
    let title = |text: &str| Object::string_literal(text);
    let marks = [
        (root, dictionary! { "First" => secret, "Last" => empty, "Count" => 4 }),
        (
            secret,
            dictionary! { "Title" => title("SECRET person"), "Dest" => to(private), "First" => child, "Last" => child, "Next" => empty },
        ),
        (child, dictionary! { "Title" => title("Public child"), "Dest" => to(public), "Parent" => secret }),
        // Without a page of its own, and with nothing left under it.
        (
            empty,
            dictionary! { "Title" => title("SECRET group"), "First" => gone, "Last" => gone, "Prev" => secret },
        ),
        (gone, dictionary! { "Title" => title("SECRET item"), "Dest" => to(private), "Parent" => empty }),
    ];
    for (id, mark) in marks {
        pdf.doc.objects.insert(id, mark.into());
    }
    pdf.catalog_mut().set("Outlines", root);

    let new = assert_first_page_is_clean(pdf, "bookmarks");

    let outlines = dict_at(&new, new.catalog().unwrap(), "Outlines");
    let first = dict_at(&new, outlines, "First");
    assert_eq!(first.get(b"Title").unwrap().as_str().unwrap(), b"Public child");
    assert_eq!(first.get(b"Parent").unwrap(), new.catalog().unwrap().get(b"Outlines").unwrap());
}

#[test]
fn says_when_pictures_of_other_pages_may_still_be_there() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["", ""]);
    let private = picture(&mut pdf, "Other pixels");
    let resources = pdf.doc.add_object(dictionary! { "XObject" => dictionary! { "B" => private } });
    for page in 0..2 {
        pdf.page_mut(page).set("Resources", resources);
    }
    let unknown = Stream::new(dictionary! { "Filter" => "NoSuchFilter" }, b"/A Do".to_vec());
    let unknown = pdf.doc.add_object(unknown);
    pdf.page_mut(0).set("Contents", unknown);

    let (_, warnings) = take(&dir, pdf, &choose(&[0]));

    assert!(warnings.iter().any(|warning| warning.contains("may still be hidden")), "{warnings:?}");
}
