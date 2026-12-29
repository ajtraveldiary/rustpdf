//! Removes every trace of the pages that were left out: bookmarks and links to them, their form
//! fields, and whatever belongs to the document as a whole and could still mention them.

use std::collections::{BTreeMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::objects::{array_entry, dict_entry, entry, resolve};
use super::trim::Trimmer;

/// Bookmarks or form fields nested deeper than this are not from a real document.
const MAX_DEPTH: usize = 64;
/// What may stay of the catalog. Everything else describes the whole document, and programs keep things
/// there such as attached files, a picture of the first page or a private copy of all pages.
const KEPT_KEYS: [&[u8]; 11] = [
    b"Type",
    b"Version",
    b"Extensions",
    b"PageLayout",
    b"PageMode",
    b"ViewerPreferences",
    b"Lang",
    b"OutputIntents",
    b"OCProperties",
    b"AcroForm",
    b"Outlines",
];

/// The catalog, the page tree and the accessibility tree. A signature or a link may refer to them, and
/// through them to every page.
pub fn whole_document_parts(doc: &Document, pages: &[ObjectId]) -> HashSet<ObjectId> {
    let mut parts: HashSet<ObjectId> = reference(&doc.trailer, b"Root").into_iter().collect();
    for page in pages {
        let mut parent = doc.get_dictionary(*page).ok().and_then(|page| reference(page, b"Parent"));
        while let Some(id) = parent.filter(|id| parts.insert(*id)) {
            parent = doc.get_dictionary(id).ok().and_then(|node| reference(node, b"Parent"));
        }
    }
    let mut pending: Vec<&Object> =
        doc.catalog().and_then(|catalog| catalog.get(b"StructTreeRoot")).into_iter().collect();
    while let Some(part) = pending.pop() {
        if let Ok(id) = part.as_reference()
            && !parts.insert(id)
        {
            continue;
        }
        match resolve(doc, part) {
            Some(Object::Array(items)) => pending.extend(items),
            Some(Object::Dictionary(element)) => pending.extend(element.get(b"K").ok()),
            _ => {}
        }
    }
    parts
}

pub struct Pruned {
    /// The changed objects.
    pub edits: BTreeMap<ObjectId, Object>,
    /// What nothing may refer to any more.
    pub gone: HashSet<ObjectId>,
    /// Whether pictures of other pages may still be there, because a page could not be read.
    pub may_hold_more: bool,
}

pub struct Pruner<'a> {
    source: &'a Document,
    /// Pages and form fields that are left out.
    gone: HashSet<ObjectId>,
    /// Comments, links and form boxes on the pages that stay.
    annotations: HashSet<ObjectId>,
    edits: BTreeMap<ObjectId, Object>,
    trimmer: Trimmer<'a>,
    /// Whether any page is left out at all. If not, the document stays as it is.
    needed: bool,
}

impl<'a> Pruner<'a> {
    pub fn new(source: &'a Document, all: &[ObjectId], kept: &[ObjectId]) -> Self {
        let kept: HashSet<ObjectId> = kept.iter().copied().collect();
        let left_out = || all.iter().filter(|page| !kept.contains(page));
        let annotations = annotations_on(source, kept.iter());
        let others = annotations_on(source, left_out());
        let gone: HashSet<ObjectId> =
            left_out().copied().chain(others.difference(&annotations).copied()).collect();
        let needed = !gone.is_empty();
        Self { source, gone, annotations, edits: BTreeMap::new(), trimmer: Trimmer::new(source), needed }
    }

    pub fn is_needed(&self) -> bool {
        self.needed
    }

    pub fn page(&mut self, id: ObjectId) -> Dictionary {
        let mut page = self.source.get_dictionary(id).cloned().unwrap_or_default();
        if !self.needed {
            return page;
        }
        // Its place in the accessibility tree and in article threads, neither of which is kept.
        page.remove(b"StructParents");
        page.remove(b"B");
        // Programs may keep a private copy of the whole document here.
        page.remove(b"PieceInfo");
        let annotations = array_entry(self.source, &page, b"Annots");
        let leads_nowhere = |annotation: &Object| {
            self.source
                .dereference(annotation)
                .is_ok_and(|(_, found)| found.as_dict().is_ok_and(|dict| self.leads_to_gone_page(dict)))
        };
        if annotations.iter().any(leads_nowhere) {
            let left: Vec<Object> = annotations.into_iter().filter(|item| !leads_nowhere(item)).collect();
            page.set("Annots", left);
        }
        self.trimmer.page(id, &mut page);
        page
    }

    pub fn catalog(&mut self) -> Dictionary {
        let catalog = self.source.catalog().cloned().unwrap_or_default();
        if !self.needed {
            return catalog;
        }
        let mut catalog: Dictionary =
            catalog.into_iter().filter(|(key, _)| KEPT_KEYS.contains(&key.as_slice())).collect();
        let mut visited = HashSet::new();
        if let Some(form) = dict_entry(self.source, &catalog, b"AcroForm") {
            match self.form(form, &mut visited) {
                Some(form) => catalog.set("AcroForm", form),
                None => drop(catalog.remove(b"AcroForm")),
            }
        }
        self.other_fields(&mut visited);
        let outlines = reference(&catalog, b"Outlines");
        if !outlines.is_some_and(|outlines| self.outlines(outlines)) {
            catalog.remove(b"Outlines");
            catalog.remove(b"PageMode");
        }
        catalog
    }

    pub fn finish(self) -> Pruned {
        let Self { mut edits, gone, trimmer, .. } = self;
        let (drawings, may_hold_more) = trimmer.finish();
        edits.extend(drawings);
        Pruned { edits, gone, may_hold_more }
    }

    fn leads_to_gone_page(&self, dict: &Dictionary) -> bool {
        target_page(self.source, dict).is_some_and(|page| self.gone.contains(&page))
    }

    fn form(&mut self, form: &Dictionary, visited: &mut HashSet<ObjectId>) -> Option<Dictionary> {
        let mut fields = array_entry(self.source, form, b"Fields");
        fields.retain(|field| self.keep_field(field, visited, 0));
        if fields.is_empty() {
            return None;
        }
        let mut form = form.clone();
        form.set("Fields", fields);
        // This holds the answers of the whole form a second time.
        form.remove(b"XFA");
        let mut order = array_entry(self.source, &form, b"CO");
        order.retain(|field| field.as_reference().is_ok_and(|id| !self.gone.contains(&id)));
        form.set("CO", order);
        Some(form)
    }

    /// Boxes can belong to a field that the form does not list. Its boxes on other pages go too.
    fn other_fields(&mut self, visited: &mut HashSet<ObjectId>) {
        let annotations: Vec<ObjectId> = self.annotations.iter().copied().collect();
        for annotation in annotations {
            let mut root = annotation;
            for _ in 0..MAX_DEPTH {
                let field = self.source.get_dictionary(root).ok();
                let Some(parent) = field.and_then(|field| reference(field, b"Parent")) else { break };
                root = parent;
            }
            self.keep_field(&root.into(), visited, 0);
        }
    }

    /// A field stays if one of its boxes is on a page that stays.
    fn keep_field(&mut self, field: &Object, visited: &mut HashSet<ObjectId>, depth: usize) -> bool {
        let Ok(id) = field.as_reference() else {
            return false;
        };
        let Ok(dict) = self.source.get_dictionary(id) else {
            return false;
        };
        if depth > MAX_DEPTH || !visited.insert(id) {
            return false;
        }
        let kids = array_entry(self.source, dict, b"Kids");
        let mut left = kids.clone();
        left.retain(|kid| self.keep_field(kid, visited, depth + 1));
        if left.is_empty() && !self.annotations.contains(&id) {
            self.gone.insert(id);
            return false;
        }
        if left.len() < kids.len() {
            let mut dict = dict.clone();
            dict.set("Kids", left);
            self.edits.insert(id, Object::Dictionary(dict));
        }
        true
    }

    /// Returns whether any bookmark is left.
    fn outlines(&mut self, root: ObjectId) -> bool {
        let Ok(dict) = self.source.get_dictionary(root) else {
            return false;
        };
        let bookmarks = self.bookmarks_under(dict, &mut HashSet::new(), 0);
        let children = self.link(root, bookmarks);
        self.edits.insert(root, Object::Dictionary(with_children(dict.clone(), &children)));
        !children.is_empty()
    }

    /// The bookmarks that stay, in order. Those under one that goes move up into its place.
    fn bookmarks_under(
        &mut self,
        dict: &Dictionary,
        visited: &mut HashSet<ObjectId>,
        depth: usize,
    ) -> Vec<(ObjectId, Dictionary)> {
        let mut kept = Vec::new();
        let mut next = reference(dict, b"First");
        while let Some(id) = next.filter(|id| depth <= MAX_DEPTH && visited.insert(*id)) {
            let Ok(item) = self.source.get_dictionary(id) else {
                break;
            };
            next = reference(item, b"Next");
            let children = self.bookmarks_under(item, visited, depth + 1);
            // A title that only grouped bookmarks which are gone says something about them.
            let is_group = item.has(b"First") && !item.has(b"Dest") && !item.has(b"A");
            if self.leads_to_gone_page(item) || (is_group && children.is_empty()) {
                kept.extend(children);
                continue;
            }
            let children = self.link(id, children);
            let mut item = with_children(item.clone(), &children);
            item.remove(b"SE");
            kept.push((id, item));
        }
        kept
    }

    /// Makes bookmarks the children of `parent`, and neighbours of each other.
    fn link(&mut self, parent: ObjectId, bookmarks: Vec<(ObjectId, Dictionary)>) -> Vec<ObjectId> {
        let ids: Vec<ObjectId> = bookmarks.iter().map(|(id, _)| *id).collect();
        for (place, (id, mut item)) in bookmarks.into_iter().enumerate() {
            let before = place.checked_sub(1).and_then(|place| ids.get(place));
            item.set("Parent", parent);
            set_or_remove(&mut item, "Prev", before);
            set_or_remove(&mut item, "Next", ids.get(place + 1));
            self.edits.insert(id, Object::Dictionary(item));
        }
        ids
    }
}

/// The comments, links and form boxes on some pages.
fn annotations_on<'p>(doc: &Document, pages: impl Iterator<Item = &'p ObjectId>) -> HashSet<ObjectId> {
    pages
        .filter_map(|page| doc.get_dictionary(*page).ok())
        .flat_map(|page| array_entry(doc, page, b"Annots"))
        .filter_map(|annotation| annotation.as_reference().ok())
        .collect()
}

fn with_children(mut item: Dictionary, children: &[ObjectId]) -> Dictionary {
    set_or_remove(&mut item, "First", children.first());
    set_or_remove(&mut item, "Last", children.last());
    // A negative count means the entry starts collapsed.
    let collapsed = item.get(b"Count").and_then(Object::as_i64).is_ok_and(|count| count < 0);
    let count = children.len() as i64;
    match count {
        0 => drop(item.remove(b"Count")),
        _ => item.set("Count", if collapsed { -count } else { count }),
    }
    item
}

fn set_or_remove(dict: &mut Dictionary, key: &str, value: Option<&ObjectId>) {
    match value {
        Some(id) => dict.set(key, *id),
        None => drop(dict.remove(key.as_bytes())),
    }
}

fn reference(dict: &Dictionary, key: &[u8]) -> Option<ObjectId> {
    dict.get(key).and_then(Object::as_reference).ok()
}

/// The page a bookmark or a link goes to, if that is in this document.
fn target_page(doc: &Document, dict: &Dictionary) -> Option<ObjectId> {
    let destination = entry(doc, dict, b"Dest").or_else(|| {
        let action = dict_entry(doc, dict, b"A")?;
        let is_inside = action.get(b"S").and_then(Object::as_name).is_ok_and(|kind| kind == b"GoTo");
        if is_inside { entry(doc, action, b"D") } else { None }
    })?;
    destination.as_array().ok()?.first()?.as_reference().ok()
}
