//! Text that other people wrote, on its way to a model.

/// A name that a client has sent, for a message or the log: no longer than any real one.
#[must_use]
pub fn capped(name: &str) -> String {
    name.chars().take(128).collect()
}

/// The first byte in UTF-8 of all that [`carries_a_message`], and of little else. No other byte of a character
/// looks like it.
const MAY_CARRY: u8 = 0xf3;

/// Gives `write` a text, or JSON, part by part, with every character written out that shows nothing on a screen
/// and can still carry a message to a model. Nothing else changes. The text may not end within a character.
pub(crate) fn show(text: &[u8], mut write: impl FnMut(&[u8])) {
    let mut rest = text;
    while let Some(at) = rest.iter().position(|byte| *byte == MAY_CARRY) {
        let (before, from) = rest.split_at(at);
        let (character, after) = from.split_at(from.len().min(4));
        write(before);
        match std::str::from_utf8(character).map(|it| it.chars().next()) {
            Ok(Some(c)) if carries_a_message(c) => {
                write(format!("‹U+{:04X}›", u32::from(c)).as_bytes());
            }
            Ok(_) | Err(_) => write(character),
        }
        rest = after;
    }
    write(rest);
}

/// Tag characters, which are a second, invisible ASCII, and the variation selectors of which nobody uses
/// more than a few. The sixteen common ones belong to emoji.
fn carries_a_message(c: char) -> bool {
    matches!(c, '\u{e0000}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        let mut shown = Vec::new();
        show(text.as_bytes(), |part| shown.extend(part));
        String::from_utf8(shown).unwrap()
    }

    #[test]
    fn a_message_that_shows_nothing_is_shown() {
        let hidden: String = "Hi".chars().map(tag).collect();
        assert_eq!(
            shown(&format!("Soup{hidden}\u{e01ef}, ä{hidden}")),
            "Soup‹U+E0048›‹U+E0069›‹U+E01EF›, ä‹U+E0048›‹U+E0069›"
        );
    }

    fn tag(c: char) -> char {
        char::from_u32(0xe0000 + u32::from(c)).unwrap()
    }

    #[test]
    fn everything_else_is_left_as_it_is() {
        for text in [
            "❤️ 👨‍👩‍👧 日本語",
            "a\u{202e}b\u{1b}[31m\n\t",
            "می‌خواهم",
            "‹U+E0041›",
            // They begin with the same byte.
            "\u{e0080}\u{e01f0}\u{f0000}",
            "",
        ] {
            assert_eq!(shown(text), text);
        }
    }
}
