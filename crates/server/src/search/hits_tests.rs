use zettel_find::Typing;

use super::*;

#[test]
fn a_word_is_shown_as_it_was_typed() {
    for (text, folded, shown) in [
        ("annual Übermut, please", "ubermut", "Übermut"),
        ("(Café)", "cafe", "Café"),
        // One of several in one piece of text is shown as the analyzer has it.
        ("wi-fi", "fi", "fi"),
        ("something else", "soup", "soup"),
    ] {
        assert_eq!(as_typed(text, folded), shown);
    }
}
