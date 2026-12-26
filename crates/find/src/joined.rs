//! Two typed words that are one: "wi fi" is `wifi`, and "18 000" is `18000`.

use zettel_text::{Pattern, WordEnd};

use crate::constants::{JOINED, PREFIX};
use crate::quality::is_number;
use crate::terms::Term;
use crate::understand::offer_word;
use crate::vocabulary::Vocabulary;

/// Lets each pair of neighbours also mean the word they make together, if there is one.
pub(crate) fn add(terms: &mut [Term], words: &dyn Vocabulary) {
    for at in 1..terms.len() {
        let Some([first, second]) = terms.get_mut(at - 1..=at) else {
            return;
        };
        let (Some(start), Some(end)) = (&first.typed, &second.typed) else {
            continue;
        };
        let text = format!("{}{}", start.text, end.text);
        // More digits would make another number.
        let end = if is_number(&text) {
            WordEnd::Whole
        } else {
            end.end
        };
        let joined = Pattern { text, end };
        if words.count(&joined.text, joined.end) > 0 {
            offer_word(first, &joined, JOINED, PREFIX);
            offer_word(second, &joined, JOINED, PREFIX);
        }
    }
}
