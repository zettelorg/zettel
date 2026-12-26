//! Text that other people wrote, on its way to a model or to the person who approves a call.

use std::fmt::Write as _;

use serde_json::Value;

/// How much of a title is in the line that a person approves.
const TITLE_CHARS: usize = 60;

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
/// around, or push the rest out of sight.
pub(crate) fn title(raw: &str) -> String {
    let shown = raw.chars().filter(|c| !is_out_of_place(*c));
    let words: String = shown
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(TITLE_CHARS) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None if line.is_empty() => "…".to_owned(),
        None => line,
    }
}

/// Quotes, what a quotation in JSON or Markdown begins or ends with, and what shows nothing or changes the
/// direction. Line breaks are white space here.
fn is_out_of_place(c: char) -> bool {
    let is_quote = matches!(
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
    );
    let is_hidden = (c.is_control() && !c.is_whitespace())
        || carries_a_message(c)
        || matches!(
            c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        );
    is_quote || is_hidden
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
            ("❤️ 日本", "❤️ 日本"),
        ] {
            assert_eq!(title(raw), shown, "{raw:?}");
        }
        let long = "ä".repeat(61);
        assert_eq!(title(&long), format!("{}…", "ä".repeat(60)));
        assert_eq!(title(&long[2..]), "ä".repeat(60));
    }
}
