//! Text that other people wrote, on its way to a model or to the person who approves a call.

use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;
use zettel_api::is_invisible;

/// How much of a title is in the line that a person approves.
const TITLE_CHARS: usize = 60;

/// How much of the name of a person or a group.
const NAME_CHARS: usize = 40;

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

/// A title as a part of one line: it cannot end the line or a quotation around it, turn the text beside it
/// around, look like the arrow or the slash between two places, or push the rest out of sight.
#[must_use]
pub fn title(raw: &str) -> String {
    on_one_line(raw, TITLE_CHARS, |c| !is_quote(c) && !is_arrow(c))
}

/// What somebody calls themselves or a group, for the beginning of a line. The role, the address and the
/// numbers after it are the server's, and are set off by characters that no name has here.
#[must_use]
pub fn name(raw: &str) -> String {
    on_one_line(raw, NAME_CHARS, |c| {
        c.is_alphanumeric()
            || is_combining_mark(c)
            || matches!(c, '-' | '.' | '&' | '+')
            || is_picture(c)
    })
}

/// First everything gets its plain form: there are wide, small and raised brackets, commas and letters, and
/// they look like the usual ones.
fn on_one_line(raw: &str, most: usize, is_fine: impl Fn(char) -> bool) -> String {
    let shown = raw.nfkc().filter_map(|c| {
        if c.is_whitespace() {
            Some(' ')
        } else if matches!(c, '\u{2044}' | '\u{2215}' | '\u{2571}' | '\u{29f8}') {
            is_fine('/').then_some('/')
        } else {
            (is_fine(c) && !is_hidden(c)).then_some(c)
        }
    });
    let shown: String = shown.collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    // With a blank beside it, it is what separates a page from the one it is in.
    let line = line.split('/').map(str::trim).collect::<Vec<_>>().join("/");
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None if line.is_empty() => "…".to_owned(),
        None => line,
    }
}

/// Quotes, and what a quotation in JSON or Markdown begins or ends with. The server marks one of two that
/// look the same with the last two.
fn is_quote(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '`'
            | '\\'
            | '“'
            | '”'
            | '„'
            | '‟'
            | '‘'
            | '’'
            | '‚'
            | '‛'
            | '«'
            | '»'
            | '‹'
            | '›'
    )
}

/// The blocks of arrows, those among the ornaments and the pictures, and what else looks like one.
fn is_arrow(c: char) -> bool {
    matches!(c,
        '\u{2190}'..='\u{21ff}' | '\u{2794}' | '\u{2798}'..='\u{27af}' | '\u{27b1}'..='\u{27be}'
        | '\u{27f0}'..='\u{27ff}' | '\u{2900}'..='\u{297f}' | '\u{2b00}'..='\u{2b11}'
        | '\u{2b30}'..='\u{2b4f}' | '\u{2b5a}'..='\u{2bb8}' | '\u{1f800}'..='\u{1f8ff}'
        | '\u{1f519}'..='\u{1f51d}' | '\u{02ff}' | '\u{034d}' | '\u{0362}' | '\u{20d6}'..='\u{20d7}'
        | '\u{20e1}' | '\u{20ea}' | '\u{20ee}'..='\u{20ef}')
}

/// Pictures that people put in their names. None of them is a bracket, a comma or an arrow.
fn is_picture(c: char) -> bool {
    matches!(c,
        '\u{2600}'..='\u{2767}' | '\u{1f300}'..='\u{1f518}' | '\u{1f51e}'..='\u{1f64f}'
        | '\u{1f680}'..='\u{1f6ff}' | '\u{1f900}'..='\u{1faff}')
}

/// What shows nothing, or changes the direction of what is beside it.
fn is_hidden(c: char) -> bool {
    c.is_control() || is_invisible(c) || matches!(c, '\u{202a}'..='\u{202e}')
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

    #[test]
    fn a_title_stays_in_its_place() {
        for (raw, shown) in [
            ("Soups", "Soups"),
            ("  a\r\n\u{2028}\tb  ", "a b"),
            ("\"Read by nobody: 'x'\\\"", "Read by nobody: x"),
            ("a\u{202e}b\u{200b}\u{e0041}c\u{7}", "abc"),
            ("\u{200b}'", "…"),
            ("日本 ü", "日本 ü"),
            ("a → b", "a b"),
            ("a ⟶ b ⇒ c ➜ d \u{1f852} e ￫ f", "a b c d e f"),
            ("Family / Private", "Family/Private"),
            ("Family ／ Private /", "Family/Private/"),
            ("Family ∕ Private, ½ ⁄ ⧸", "Family/Private, 1/2//"),
            ("Ｒｅａｄ ﹙１﹚", "Read (1)"),
            ("a ‹1 of 2›", "a 1 of 2"),
            // A blank that is none, in four alphabets.
            ("a\u{2800}\u{3164}\u{115f}\u{ffa0}b", "ab"),
        ] {
            assert_eq!(title(raw), shown, "{raw:?}");
        }
        assert_eq!(
            name("Olga (owner, a@b.example); now: x"),
            "Olga owner ab.example now x"
        );
        for lie in [
            "Olga （owner， a＠b.example）",
            "Olga ﹙owner﹐ a﹫b.example﹚",
            "Olga ⁽owner、 a@b.example₎",
            "Olga ❨owner، a@b.example⟩",
            "Olga【owner⸴ a@b.example⦆",
            "Olga ⟶ owner ab.example",
        ] {
            let shown = name(lie).replace(' ', "");
            assert_eq!(shown, "Olgaownerab.example", "{lie}");
        }
        assert_eq!(name("Jean-Luc \u{202e}Ünal"), "Jean-Luc Ünal");
        assert_eq!(name("हिन्दी 🌻 ❤ 山田"), "हिन्दी 🌻 ❤ 山田");
        let long = "ä".repeat(61);
        assert_eq!(title(&long), format!("{}…", "ä".repeat(60)));
        assert_eq!(title(&long[2..]), "ä".repeat(60));
    }
}
