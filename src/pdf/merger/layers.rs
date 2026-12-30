//! Optional content, which viewers call layers. Without it, hidden layers would show up.

use lopdf::{Dictionary, Document, Object, dictionary};

use crate::pdf::objects::{array_entry, dict_entry};

/// Default-view lists that can simply be joined.
const JOINED_KEYS: [&[u8]; 4] = [b"Order", b"Locked", b"RBGroups", b"AS"];

#[derive(Default)]
pub struct LayerMerger {
    layers: Vec<Object>,
    hidden: Vec<Object>,
    joined: [Vec<Object>; JOINED_KEYS.len()],
}

impl LayerMerger {
    pub fn add(&mut self, doc: &Document, catalog: &Dictionary) {
        let Some(properties) = dict_entry(doc, catalog, b"OCProperties") else {
            return;
        };
        let layers = array_entry(doc, properties, b"OCGs");
        if let Some(view) = dict_entry(doc, properties, b"D") {
            self.hidden.extend(hidden_layers(doc, view, &layers));
            for (list, key) in self.joined.iter_mut().zip(JOINED_KEYS) {
                list.extend(array_entry(doc, view, key));
            }
        }
        self.layers.extend(layers);
    }

    pub fn finish(self) -> Option<Dictionary> {
        if self.layers.is_empty() {
            return None;
        }
        let mut view = dictionary! { "OFF" => self.hidden };
        for (list, key) in self.joined.into_iter().zip(JOINED_KEYS) {
            if !list.is_empty() {
                view.set(key, list);
            }
        }
        Some(dictionary! { "OCGs" => self.layers, "D" => view })
    }
}

fn hidden_layers(doc: &Document, view: &Dictionary, layers: &[Object]) -> Vec<Object> {
    let hidden_by_default =
        view.get(b"BaseState").and_then(Object::as_name).is_ok_and(|state| state == b"OFF");
    if !hidden_by_default {
        return array_entry(doc, view, b"OFF");
    }
    let shown = array_entry(doc, view, b"ON");
    layers.iter().filter(|layer| !shown.contains(layer)).cloned().collect()
}
