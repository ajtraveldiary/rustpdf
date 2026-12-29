//! Writes Malayalam the way keyboards do today, so that what people type is found.
//!
//! Tesseract learned from older text. That has three characters for letters such as ർ, which have one
//! of their own by now, and often an invisible one after a ് at the end of a word.

use lopdf::content::Content;
use lopdf::{Document, Object};

const VIRAMA: u16 = 0x0D4D;
const JOINER: u16 = 0x200D;
const NON_JOINER: u16 = 0x200C;
const SPACE: u16 = 0x0020;
const MALAYALAM: std::ops::RangeInclusive<u16> = 0x0D00..=0x0D7F;
/// Letters, and what they become with a virama and a joiner after them: ൺ ൻ ർ ൽ ൾ ൿ
const CHILLUS: [(u16, u16); 6] = [
    (0x0D23, 0x0D7A),
    (0x0D28, 0x0D7B),
    (0x0D30, 0x0D7C),
    (0x0D32, 0x0D7D),
    (0x0D33, 0x0D7E),
    (0x0D15, 0x0D7F),
];

/// Changes the words in a PDF by Tesseract, where each letter is two bytes with its Unicode number.
pub fn modernize(doc: &mut Document) -> lopdf::Result<()> {
    let pages: Vec<_> = doc.page_iter().collect();
    for page in pages {
        let mut content = doc.get_and_decode_page_content(page)?;
        modernize_words(&mut content);
        doc.change_page_content(page, content.encode()?)?;
    }
    Ok(())
}

/// The same for plain text.
pub fn modern_text(old: &str) -> String {
    String::from_utf16_lossy(&modern(&old.encode_utf16().collect::<Vec<_>>()))
}

fn modernize_words(content: &mut Content) {
    // Where the width of the letters was last set. Tesseract does so before each word.
    let mut stretch = None;
    for at in 0..content.operations.len() {
        match content.operations[at].operator.as_str() {
            "Tz" => stretch = Some(at),
            "TJ" => {
                let change = modernize_word(&mut content.operations[at].operands);
                // Fewer letters have to be wider to cover the same word on the scan.
                let width = stretch.take().and_then(|at| content.operations[at].operands.first_mut());
                if let (Some(change), Some(width)) = (change, width)
                    && let Ok(old) = width.as_float()
                {
                    *width = Object::Real(f64::from(old) * change);
                }
            }
            _ => {}
        }
    }
}

/// Returns how many times fewer letters there are now, if any have changed.
fn modernize_word(operands: &mut [Object]) -> Option<f64> {
    let [Object::Array(parts)] = operands else { return None };
    let (mut before, mut after) = (0, 0);
    for part in parts {
        let Object::String(text, _) = part else { continue };
        let old: Vec<u16> = text.as_chunks().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
        let new = modern(&old);
        // The space after a word is not part of its width.
        let count = |letters: &[u16]| letters.iter().filter(|letter| **letter != SPACE).count();
        before += count(&old);
        after += count(&new);
        if new != old {
            *text = new.iter().flat_map(|letter| letter.to_be_bytes()).collect();
        }
    }
    (after > 0 && after < before).then_some(before as f64 / after as f64)
}

fn modern(old: &[u16]) -> Vec<u16> {
    let mut new = Vec::with_capacity(old.len());
    let mut rest = old;
    while let Some((&letter, after)) = rest.split_first() {
        let chillu = CHILLUS.iter().find(|(plain, _)| *plain == letter).map(|(_, chillu)| *chillu);
        if let (Some(chillu), [VIRAMA, JOINER, left @ ..]) = (chillu, after) {
            new.push(chillu);
            rest = left;
            continue;
        }
        // Inside a word it keeps two letters apart. At the end it does nothing.
        let ends_word = !after.first().is_some_and(|next| MALAYALAM.contains(next));
        let is_needless = letter == NON_JOINER && ends_word && new.last() == Some(&VIRAMA);
        if !is_needless {
            new.push(letter);
        }
        rest = after;
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_get_the_character_that_keyboards_type() {
        assert_eq!(modern_text("കരാര\u{d4d}\u{200d} "), "കരാ\u{d7c} ");
        assert_eq!(modern_text("നല\u{d4d}\u{200d}കണം."), "ന\u{d7d}കണം.");
        assert_eq!(modern_text("അവന\u{d4d}\u{200d}"), "അവ\u{d7b}");
        assert_eq!(modern_text("മുമ്പ്\u{200c} "), "മുമ്പ് ");
        assert_eq!(modern_text("ആണ്\u{200c}."), "ആണ്.");
    }

    #[test]
    fn other_text_stays_as_it_is() {
        for text in ["Rent, Rs 12,500", "അമ്മ പറഞ്ഞു", "തമിഴ്\u{200c}നാട്", ""]
        {
            assert_eq!(modern_text(text), text);
        }
    }

    #[test]
    fn a_word_stays_as_wide_as_it_was() {
        // Six letters become four.
        let page = b"BT 87.56 Tz [ <0D150D300D3E0D300D4D200D0020> ] TJ 50 Tz [ <00410020> ] TJ ET";
        let mut content = Content::decode(page).unwrap();

        modernize_words(&mut content);

        let width = |at: usize| content.operations[at].operands[0].as_float().unwrap();
        assert!((width(1) - 87.56 * 6.0 / 4.0).abs() < 0.01, "{}", width(1));
        assert_eq!(width(3), 50.0);
        let word = content.operations[2].operands[0].as_array().unwrap()[0].as_str().unwrap();
        assert_eq!(word, [0x0D, 0x15, 0x0D, 0x30, 0x0D, 0x3E, 0x0D, 0x7C, 0, 0x20]);
    }
}
