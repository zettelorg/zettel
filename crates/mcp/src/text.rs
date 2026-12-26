//! Text that other people wrote, on its way to a model or to the person who approves a call.

use std::fmt::Write as _;

use serde_json::Value;
use zettel_api::is_invisible;

/// How much of a title is in the line that a person approves.
const TITLE_CHARS: usize = 60;

/// How much of the name of a person or a group.
const NAME_CHARS: usize = 40;

/// A name that a client has sent, for a message or the log: no longer than any real one.
pub(crate) fn capped(name: &str) -> String {
    name.chars().take(128).collect()
}

/// The same value with every character written out that shows nothing on a screen and can still carry a
/// message to a model. Nothing else changes.
pub(crate) fn visible(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(written_out(text)),
        Value::Array(items) => Value::Array(items.into_iter().map(visible).collect()),
        Value::Object(fields) => {
            let fields = fields.into_iter();
            Value::Object(fields.map(|(k, v)| (written_out(k), visible(v))).collect())
        }
        plain @ (Value::Null | Value::Bool(_) | Value::Number(_)) => plain,
    }
}

fn written_out(text: String) -> String {
    if !text.contains(carries_a_message) {
        return text;
    }
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        if carries_a_message(c) {
            // Writing to a string cannot fail.
            let _ = write!(shown, "‹U+{:04X}›", u32::from(c));
        } else {
            shown.push(c);
        }
    }
    shown
}

/// Tag characters, which are a second, invisible ASCII, and the variation selectors of which nobody uses
/// more than a few. The sixteen common ones belong to emoji.
fn carries_a_message(c: char) -> bool {
    matches!(c, '\u{e0000}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// A title as a part of one line: it cannot end the line or a quotation around it, turn the text beside it
/// around, look like the arrow between two places, or push the rest out of sight.
#[must_use]
pub fn title(raw: &str) -> String {
    on_one_line(raw, TITLE_CHARS, |c| !is_quote(c) && c != '→')
}

/// What somebody calls themselves or a group, for the beginning of a line. The role, the address and the
/// numbers after it are the server's, and are set off by characters that no name has here.
#[must_use]
pub fn name(raw: &str) -> String {
    on_one_line(raw, NAME_CHARS, |c| {
        c.is_alphanumeric()
            || matches!(c, '-' | '.' | '&' | '+')
            || (!c.is_ascii() && !is_quote(c) && c != '→')
    })
}

fn on_one_line(raw: &str, most: usize, is_fine: impl Fn(char) -> bool) -> String {
    let shown = raw.chars().filter_map(|c| {
        if c.is_whitespace() {
            Some(' ')
        } else {
            (is_fine(c) && !is_hidden(c)).then_some(c)
        }
    });
    let shown: String = shown.collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None if line.is_empty() => "…".to_owned(),
        None => line,
    }
}

/// Quotes, and what a quotation in JSON or Markdown begins or ends with.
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

/// What shows nothing, or changes the direction of what is beside it.
fn is_hidden(c: char) -> bool {
    c.is_control() || is_invisible(c) || matches!(c, '\u{202a}'..='\u{202e}')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_message_that_shows_nothing_is_shown() {
        let hidden: String = "Hi".chars().map(tag).collect();
        let value = json!({
            "title": format!("Soup{hidden}\u{e01ef}"),
            "tags": [{ (hidden.clone()): hidden }],
            "count": 1, "icon": null, "ok": true,
        });
        assert_eq!(
            visible(value),
            json!({
                "title": "Soup‹U+E0048›‹U+E0069›‹U+E01EF›",
                "tags": [{ "‹U+E0048›‹U+E0069›": "‹U+E0048›‹U+E0069›" }],
                "count": 1, "icon": null, "ok": true,
            })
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
        ] {
            assert_eq!(visible(json!(text)), json!(text));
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
            // A blank that is none, in four alphabets.
            ("a\u{2800}\u{3164}\u{115f}\u{ffa0}b", "ab"),
        ] {
            assert_eq!(title(raw), shown, "{raw:?}");
        }
        assert_eq!(
            name("Olga (owner, a@b.example); now: x"),
            "Olga owner ab.example now x"
        );
        assert_eq!(name("Jean-Luc \u{202e}Ünal"), "Jean-Luc Ünal");
        let long = "ä".repeat(61);
        assert_eq!(title(&long), format!("{}…", "ä".repeat(60)));
        assert_eq!(title(&long[2..]), "ä".repeat(60));
    }
}
