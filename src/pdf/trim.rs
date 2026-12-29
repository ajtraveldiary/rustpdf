//! Takes the fonts, pictures and drawings of other pages off a page.
//!
//! Many programs give every page the same list of everything in the document. Copying that list with
//! one page would copy the pictures of all others too.

use std::collections::{BTreeMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use super::objects::{MOST_CONTENT, array_entry, dict_entry, entry, resolve};

/// The lists to shorten. Colour spaces can be used without being named, and hold nothing private.
const LISTS: [&[u8]; 6] = [b"XObject", b"Pattern", b"Font", b"Shading", b"ExtGState", b"Properties"];

pub struct Trimmer<'a> {
    source: &'a Document,
    /// Drawings with a list of their own, which still have to be looked at.
    pending: Vec<ObjectId>,
    seen: HashSet<ObjectId>,
    /// Whether something kept its whole list, because what it uses could not be read.
    gave_up: bool,
}

impl<'a> Trimmer<'a> {
    pub fn new(source: &'a Document) -> Self {
        Self { source, pending: Vec::new(), seen: HashSet::new(), gave_up: false }
    }

    /// Leaves only what the page uses in its `Resources`.
    pub fn page(&mut self, id: ObjectId, page: &mut Dictionary) {
        let doc = self.source;
        let mut borrowed = Vec::new();
        for annotation in array_entry(doc, page, b"Annots") {
            let looks = resolve(doc, &annotation).and_then(|found| found.as_dict().ok());
            if let Some(looks) = looks.and_then(|annotation| dict_entry(doc, annotation, b"AP")) {
                self.appearances(looks, &mut borrowed);
            }
        }
        let content = page_content(doc, id);
        let resources = dict_entry(doc, page, b"Resources");
        if let Some(resources) = resources
            && let Some(trimmed) = self.trim(content, borrowed, resources)
        {
            page.set("Resources", trimmed);
        }
    }

    /// The drawings that had to be changed, and whether pictures of other pages may still be there.
    pub fn finish(mut self) -> (BTreeMap<ObjectId, Object>, bool) {
        let mut edits = BTreeMap::new();
        while let Some(id) = self.pending.pop() {
            let Some(object) = self.source.objects.get(&id) else { continue };
            let Some(dict) = dictionary_of(object) else { continue };
            let contents = self.contents(object);
            let Some(resources) = dict_entry(self.source, dict, b"Resources") else { continue };
            if let Some(trimmed) = self.trim(contents, Vec::new(), resources) {
                let mut object = object.clone();
                match &mut object {
                    Object::Stream(stream) => stream.dict.set("Resources", trimmed),
                    Object::Dictionary(dict) => dict.set("Resources", trimmed),
                    _ => continue,
                }
                edits.insert(id, object);
            }
        }
        (edits, self.gave_up)
    }

    /// Each way an annotation can look is a drawing, or a dictionary with one for each state.
    fn appearances(&mut self, looks: &Dictionary, borrowed: &mut Vec<ObjectId>) {
        for (_, look) in looks {
            match resolve(self.source, look) {
                Some(Object::Dictionary(states)) => {
                    states.iter().for_each(|(_, state)| self.follow(state, borrowed));
                }
                _ => self.follow(look, borrowed),
            }
        }
    }

    /// `None` if nothing has to go, or if it is unknown what is used.
    fn trim(
        &mut self,
        contents: Option<Vec<Vec<u8>>>,
        borrowed: Vec<ObjectId>,
        resources: &Dictionary,
    ) -> Option<Dictionary> {
        let names = contents.and_then(|contents| self.names_used(contents, borrowed, resources));
        self.gave_up |= names.is_none();
        shortened(self.source, resources, &names?)
    }

    /// `None` if some of the content can't be read.
    fn names_used(
        &mut self,
        mut contents: Vec<Vec<u8>>,
        mut borrowed: Vec<ObjectId>,
        resources: &Dictionary,
    ) -> Option<HashSet<Vec<u8>>> {
        let doc = self.source;
        let mut names = HashSet::new();
        let mut borrowers = HashSet::new();
        loop {
            for name in contents.iter().flat_map(|content| names_in(content)) {
                if names.contains(&name) {
                    continue;
                }
                for list in LISTS.iter().filter_map(|list| dict_entry(doc, resources, list)) {
                    if let Ok(used) = list.get(&name) {
                        self.follow(used, &mut borrowed);
                    }
                }
                names.insert(name);
            }
            contents.clear();
            // Drawings without a list of their own use this one, so it must have what they need.
            for id in borrowed.drain(..).filter(|id| borrowers.insert(*id)) {
                contents.extend(doc.objects.get(&id).and_then(|object| self.contents(object))?);
            }
            if contents.is_empty() {
                return Some(names);
            }
        }
    }

    /// Finds the drawing behind a resource, and notes where its own resources are.
    fn follow(&mut self, used: &Object, borrowed: &mut Vec<ObjectId>) {
        let doc = self.source;
        // A graphics state can have a drawing as its mask.
        let mask = resolve(doc, used).and_then(|used| mask_of(doc, used.as_dict().ok()?));
        let Some(id) = mask.or_else(|| used.as_reference().ok()) else { return };
        let Some(dict) = doc.objects.get(&id).filter(|object| can_draw(object)).and_then(dictionary_of)
        else {
            return;
        };
        if dict_entry(doc, dict, b"Resources").is_none() {
            borrowed.push(id);
        } else if self.seen.insert(id) {
            self.pending.push(id);
        }
    }

    /// What a drawing, a pattern or the letters of a font consist of.
    fn contents(&self, object: &Object) -> Option<Vec<Vec<u8>>> {
        match object {
            Object::Stream(stream) => Some(vec![read(stream)?]),
            Object::Dictionary(font) => {
                let letters = dict_entry(self.source, font, b"CharProcs")?;
                let letter =
                    |(_, letter): (_, &Object)| read(resolve(self.source, letter)?.as_stream().ok()?);
                letters.iter().map(letter).collect()
            }
            _ => None,
        }
    }
}

fn mask_of(doc: &Document, state: &Dictionary) -> Option<ObjectId> {
    dict_entry(doc, state, b"SMask")?.get(b"G").ok()?.as_reference().ok()
}

fn page_content(doc: &Document, page: ObjectId) -> Option<Vec<Vec<u8>>> {
    let mut left = MOST_CONTENT;
    let part = |id| {
        let part = doc.get_object(id).ok()?.as_stream().ok()?.get_plain_content_with_limit(left).ok()?;
        left = left.checked_sub(part.len())?;
        Some(part)
    };
    doc.get_page_contents(page).into_iter().map(part).collect()
}

fn read(stream: &Stream) -> Option<Vec<u8>> {
    stream.get_plain_content_with_limit(MOST_CONTENT).ok()
}

fn dictionary_of(object: &Object) -> Option<&Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Stream(stream) => Some(&stream.dict),
        _ => None,
    }
}

/// Whether it draws with things from a list: a drawing, a pattern, or a font made of drawings.
fn can_draw(object: &Object) -> bool {
    match object {
        Object::Stream(stream) => {
            let is_form =
                stream.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|kind| kind == b"Form");
            is_form || stream.dict.has(b"PatternType")
        }
        Object::Dictionary(dict) => dict.has(b"CharProcs"),
        _ => false,
    }
}

/// Every word after a slash. Some may be something else, but none that is used is missed.
fn names_in(content: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let is_end = |byte: &u8| byte.is_ascii_whitespace() || b"\0()<>[]{}/%".contains(byte);
    content.split(|byte| *byte == b'/').skip(1).map(move |rest| {
        let length = rest.iter().position(is_end).unwrap_or(rest.len());
        unescaped(&rest[..length])
    })
}

/// `#46` in a name stands for the byte with that number.
fn unescaped(name: &[u8]) -> Vec<u8> {
    let digit = |at: usize| name.get(at).and_then(|digit| char::from(*digit).to_digit(16));
    let mut plain = Vec::with_capacity(name.len());
    let mut at = 0;
    while let Some(byte) = name.get(at) {
        match (byte, digit(at + 1), digit(at + 2)) {
            (b'#', Some(high), Some(low)) => {
                plain.push((high * 16 + low) as u8);
                at += 3;
            }
            _ => {
                plain.push(*byte);
                at += 1;
            }
        }
    }
    plain
}

fn shortened(doc: &Document, resources: &Dictionary, names: &HashSet<Vec<u8>>) -> Option<Dictionary> {
    let mut trimmed = resources.clone();
    let mut changed = false;
    for key in LISTS {
        let Some(list) = entry(doc, resources, key).and_then(|list| list.as_dict().ok()) else { continue };
        let used: Dictionary = list
            .iter()
            .filter(|(name, _)| names.contains(name.as_slice()))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if used.len() < list.len() {
            trimmed.set(key, used);
            changed = true;
        }
    }
    changed.then_some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names_however_they_are_written() {
        let names: Vec<Vec<u8>> = names_in(b"/F1 12 Tf/Im#20A Do\n[/P<</Q(x)>>]/#4 /").collect();

        assert_eq!(names, [b"F1".as_slice(), b"Im A", b"P", b"Q", b"#4", b""]);
    }
}
