//! Fillable forms. A PDF holds one form, so the fields of every file move into a shared one.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string, dictionary, text_string};

use super::objects::{array_entry, dict_entry, entry};

type FontRenames = HashMap<Vec<u8>, Vec<u8>>;

#[derive(Default)]
pub struct FormMerger {
    fields: Vec<Object>,
    field_names: HashSet<String>,
    calculation_order: Vec<Object>,
    fonts: Dictionary,
    other_resources: Dictionary,
    needs_appearances: bool,
    has_signature: bool,
}

impl FormMerger {
    pub fn add(&mut self, doc: &mut Document, catalog: &Dictionary, file: &str, warnings: &mut Vec<String>) {
        let Some(form) = dict_entry(doc, catalog, b"AcroForm").cloned() else {
            return;
        };
        if entry(doc, &form, b"XFA").is_some() {
            warnings.push(format!("{file}: its XFA form can't be merged. Only standard fields were kept."));
        }
        let fields = array_entry(doc, &form, b"Fields");
        let font_renames = self.add_resources(doc, &form);
        self.rename_clashing_fields(doc, &fields);
        apply_form_defaults(doc, &form, &fields);

        let tree = field_tree(doc, &fields);
        for id in &tree {
            rename_fonts(doc, *id, &font_renames);
        }
        if tree.iter().any(|id| is_signed(doc, *id)) {
            self.has_signature = true;
            warnings.push(format!("{file}: its digital signature is no longer valid in the merged file."));
        }
        self.needs_appearances |=
            entry(doc, &form, b"NeedAppearances").is_some_and(|value| value.as_bool().unwrap_or(false));
        self.calculation_order.extend(array_entry(doc, &form, b"CO"));
        self.fields.extend(fields);
    }

    pub fn finish(mut self) -> Option<Dictionary> {
        if self.fields.is_empty() {
            return None;
        }
        if !self.fonts.is_empty() {
            self.other_resources.set("Font", self.fonts);
        }
        let mut form = dictionary! { "Fields" => self.fields, "DR" => self.other_resources };
        if !self.calculation_order.is_empty() {
            form.set("CO", self.calculation_order);
        }
        if self.needs_appearances {
            form.set("NeedAppearances", true);
        }
        if self.has_signature {
            form.set("SigFlags", 1);
        }
        Some(form)
    }

    /// Adds a file's shared fonts, giving a new name to each one whose name is already taken.
    fn add_resources(&mut self, doc: &Document, form: &Dictionary) -> FontRenames {
        let mut renames = FontRenames::new();
        let Some(resources) = dict_entry(doc, form, b"DR") else {
            return renames;
        };
        for (name, font) in dict_entry(doc, resources, b"Font").into_iter().flat_map(Dictionary::iter) {
            let taken = |candidate: &[u8]| self.fonts.has(candidate);
            let new_name = if taken(name) {
                let mut names = (2..).map(|n| [name.as_slice(), format!("_{n}").as_bytes()].concat());
                names.find(|candidate| !taken(candidate)).unwrap_or_else(|| name.clone())
            } else {
                name.clone()
            };
            self.fonts.set(new_name.clone(), font.clone());
            if new_name != *name {
                renames.insert(name.clone(), new_name);
            }
        }
        for (kind, value) in resources.iter().filter(|(kind, _)| kind.as_slice() != b"Font") {
            if !self.other_resources.has(kind) {
                self.other_resources.set(kind.clone(), value.clone());
            }
        }
        renames
    }

    /// Fields with equal names share one value, so a name another file already uses is changed.
    fn rename_clashing_fields(&mut self, doc: &mut Document, fields: &[Object]) {
        let named: Vec<(ObjectId, String)> = fields
            .iter()
            .filter_map(|field| {
                let id = field.as_reference().ok()?;
                let name = entry(doc, doc.get_dictionary(id).ok()?, b"T")?;
                Some((id, decode_text_string(name).ok()?))
            })
            .collect();
        let own_names: HashSet<String> = named.iter().map(|(_, name)| name.clone()).collect();
        let mut renames: HashMap<&str, String> = HashMap::new();
        for name in own_names.iter().filter(|name| self.field_names.contains(*name)) {
            let free =
                |candidate: &String| !self.field_names.contains(candidate) && !own_names.contains(candidate);
            if let Some(new_name) = (2..).map(|n| format!("{name}_{n}")).find(free) {
                renames.insert(name, new_name);
            }
        }
        for (id, name) in &named {
            if let (Some(new_name), Ok(field)) = (renames.get(name.as_str()), doc.get_dictionary_mut(*id)) {
                field.set("T", text_string(new_name));
            }
        }
        let final_names = own_names.iter().map(|name| renames.get(name.as_str()).unwrap_or(name).clone());
        self.field_names.extend(final_names);
    }
}

/// Copies the form-wide text style onto fields that rely on it, as each file has its own.
fn apply_form_defaults(doc: &mut Document, form: &Dictionary, fields: &[Object]) {
    for key in [b"DA".as_slice(), b"Q"] {
        let Some(default) = entry(doc, form, key).cloned() else {
            continue;
        };
        for id in fields.iter().filter_map(|field| field.as_reference().ok()) {
            if let Ok(field) = doc.get_dictionary_mut(id)
                && !field.has(key)
            {
                field.set(key, default.clone());
            }
        }
    }
}

/// Every field and sub-field, each listed once.
fn field_tree(doc: &Document, fields: &[Object]) -> Vec<ObjectId> {
    let mut found = Vec::new();
    let mut visited = HashSet::new();
    let mut pending = fields.to_vec();
    while let Some(field) = pending.pop() {
        if let Ok(id) = field.as_reference()
            && visited.insert(id)
            && let Ok(dict) = doc.get_dictionary(id)
        {
            pending.extend(array_entry(doc, dict, b"Kids"));
            found.push(id);
        }
    }
    found
}

/// Only a signature field has a dictionary as its value.
fn is_signed(doc: &Document, field: ObjectId) -> bool {
    doc.get_dictionary(field).is_ok_and(|field| dict_entry(doc, field, b"V").is_some())
}

fn rename_fonts(doc: &mut Document, field: ObjectId, renames: &FontRenames) {
    if renames.is_empty() {
        return;
    }
    if let Ok(field) = doc.get_dictionary_mut(field)
        && let Ok(style) = field.get_mut(b"DA").and_then(Object::as_str_mut)
    {
        *style = with_renamed_fonts(style, renames);
    }
}

/// Replaces font names in a text style such as `/Helv 12 Tf 0 g`.
fn with_renamed_fonts(style: &[u8], renames: &FontRenames) -> Vec<u8> {
    let ends_name = |byte: &u8| byte.is_ascii_whitespace() || b"()<>[]{}/%".contains(byte);
    let mut result = Vec::with_capacity(style.len());
    let mut rest = style;
    while let Some(slash) = rest.iter().position(|byte| *byte == b'/') {
        let (before, name_onwards) = rest.split_at(slash + 1);
        let length = name_onwards.iter().position(ends_name).unwrap_or(name_onwards.len());
        let (name, after) = name_onwards.split_at(length);
        result.extend_from_slice(before);
        result.extend_from_slice(renames.get(name).map_or(name, Vec::as_slice));
        rest = after;
    }
    result.extend_from_slice(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_only_whole_font_names() {
        let renames = FontRenames::from([(b"Helv".to_vec(), b"Helv_2".to_vec())]);

        assert_eq!(with_renamed_fonts(b"0 g /Helv 12 Tf", &renames), b"0 g /Helv_2 12 Tf");
        assert_eq!(with_renamed_fonts(b"/HelvBold 9 Tf", &renames), b"/HelvBold 9 Tf");
        assert_eq!(with_renamed_fonts(b"/Helv", &renames), b"/Helv_2");
        assert_eq!(with_renamed_fonts(b"", &renames), b"");
    }
}
