//! Reading the JSON of one entry, whose shape is not guaranteed, without building a tree of it.
//!
//! The metadata is untrusted, and a parsed JSON value takes many times the memory of its text. So
//! objects and arrays are walked in place: every value stays a slice of the original text until
//! something typed is made of it.
//!
//! The export format is not versioned finely: fields come and go between Trilium releases. A field
//! of the wrong type therefore reads as absent instead of failing the import.

use std::borrow::Cow;
use std::fmt;

use serde::de::{Deserializer as _, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

use crate::text::shorten;

/// The fields of an object that somebody asked for.
#[derive(Debug)]
pub(super) struct Fields<'a> {
    names: &'static [&'static str],
    values: Vec<Option<&'a RawValue>>,
}

impl<'a> Fields<'a> {
    /// Reads the named fields of an object; `None` if the value is not an object. A repeated
    /// field counts with its last value.
    pub(super) fn read(object: &'a str, names: &'static [&'static str]) -> Option<Self> {
        let mut fields = Self {
            names,
            values: vec![None; names.len()],
        };
        each_field(object, |name, value| {
            let position = names.iter().position(|known| *known == name);
            if let Some(slot) = position.and_then(|position| fields.values.get_mut(position)) {
                *slot = Some(value);
            }
        })?;
        Some(fields)
    }

    /// A field that is present and not `null`.
    pub(super) fn get(&self, name: &str) -> Option<&'a RawValue> {
        let position = self.names.iter().position(|known| *known == name)?;
        let value = (*self.values.get(position)?)?;
        (value.get() != "null").then_some(value)
    }

    /// A string field that is not empty.
    pub(super) fn text(&self, name: &str) -> Option<String> {
        serde_json::from_str::<String>(self.get(name)?.get())
            .ok()
            .filter(|text| !text.is_empty())
    }

    /// A string field for a report, cut if it is long; empty if absent.
    pub(super) fn short_text(&self, name: &str) -> String {
        shorten(&self.text(name).unwrap_or_default())
    }

    /// A flag, off if absent. Trilium's database stores flags as 0 and 1, so both forms count.
    pub(super) fn is_set(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|value| matches!(value.get(), "true" | "1"))
    }
}

/// Calls `visit` for each field of an object. `None` if the value is not an object.
fn each_field<'a>(object: &'a str, visit: impl FnMut(&str, &'a RawValue)) -> Option<()> {
    struct Object<F>(F);

    impl<'a, F: FnMut(&str, &'a RawValue)> Visitor<'a> for Object<F> {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'a>>(mut self, mut map: A) -> Result<(), A::Error> {
            while let Some((name, value)) = map.next_entry::<Cow<'a, str>, &'a RawValue>()? {
                (self.0)(&name, value);
            }
            Ok(())
        }
    }

    serde_json::Deserializer::from_str(object)
        .deserialize_map(Object(visit))
        .ok()
}

/// How a walk over an array ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Walk<E> {
    /// It reached the end.
    Done,
    /// The value is not an array.
    NotAnArray,
    /// The visitor stopped it.
    Stopped(E),
}

/// Calls `visit` for each item of an array until it returns an error.
pub(super) fn each_item<'a, E>(
    array: &'a RawValue,
    visit: impl FnMut(&'a RawValue) -> Result<(), E>,
) -> Walk<E> {
    struct Array<'s, F, E>(F, &'s mut Option<E>);

    impl<'a, E, F: FnMut(&'a RawValue) -> Result<(), E>> Visitor<'a> for Array<'_, F, E> {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an array")
        }

        fn visit_seq<A: SeqAccess<'a>>(mut self, mut items: A) -> Result<(), A::Error> {
            while let Some(item) = items.next_element::<&'a RawValue>()? {
                if let Err(stop) = (self.0)(item) {
                    *self.1 = Some(stop);
                    return Err(A::Error::custom("stopped"));
                }
            }
            Ok(())
        }
    }

    let mut stopped = None;
    let walked =
        serde_json::Deserializer::from_str(array.get()).deserialize_seq(Array(visit, &mut stopped));
    match (stopped, walked) {
        (Some(stop), _) => Walk::Stopped(stop),
        (None, Ok(())) => Walk::Done,
        (None, Err(_)) => Walk::NotAnArray,
    }
}

/// Makes JSON such that Postgres can keep it.
pub(super) fn repair(json: String) -> String {
    let repaired = match repair_escapes(&json) {
        Cow::Borrowed(_) => json,
        Cow::Owned(repaired) => repaired,
    };
    match quote_huge_numbers(&repaired) {
        Cow::Borrowed(_) => repaired,
        Cow::Owned(quoted) => quoted,
    }
}

/// Longest number that stays one, in characters. Trilium writes positions and dates.
const MAX_NUMBER: usize = 60;

/// Makes texts of numbers that JSON allows but Postgres does not: those with some hundred thousand digits, for which an
/// exponent is enough.
fn quote_huge_numbers(json: &str) -> Cow<'_, str> {
    let mut quoted = String::new();
    let mut copied = 0;
    let mut at = 0;
    while let Some(rest) = json.get(at..).filter(|rest| !rest.is_empty()) {
        if let Some(string) = rest.strip_prefix('"') {
            at += 1 + string_length(string);
            continue;
        }
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
        let length = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        let word = rest.get(..length).unwrap_or_default();
        if is_huge(word) {
            quoted.push_str(json.get(copied..at).unwrap_or_default());
            quoted.push('"');
            quoted.push_str(word);
            quoted.push('"');
            copied = at + length;
        }
        at += length.max(1);
        // Something else than ASCII is no JSON outside of strings, and is refused when it is read.
        while !json.is_char_boundary(at) {
            at += 1;
        }
    }
    if copied == 0 {
        return Cow::Borrowed(json);
    }
    quoted.push_str(json.get(copied..).unwrap_or_default());
    Cow::Owned(quoted)
}

fn is_huge(word: &str) -> bool {
    let is_number = word.starts_with(|c: char| c.is_ascii_digit() || c == '-');
    let exponent = word.split_once(['e', 'E']).map(|(_, exponent)| exponent);
    let digits = exponent.map_or(0, |it| it.trim_start_matches(['+', '-', '0']).len());
    is_number && (word.len() > MAX_NUMBER || digits > 3)
}

/// The length of the rest of a string after its first quote, with the last one.
fn string_length(rest: &str) -> usize {
    let mut bytes = rest.bytes().enumerate();
    while let Some((at, byte)) = bytes.next() {
        match byte {
            b'"' => return at + 1,
            b'\\' => {
                bytes.next();
            }
            _ => {}
        }
    }
    rest.len()
}

/// Replaces escapes that JSON allows but Rust strings or Postgres do not: `\u0000`, and half of a
/// surrogate pair, which is what is left of an emoji when JavaScript cuts a text in the middle of
/// one. They become U+FFFD, the replacement character.
fn repair_escapes(json: &str) -> Cow<'_, str> {
    let mut repaired = String::new();
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = json.get(at..).and_then(|rest| rest.find('\\')) {
        let start = at + found;
        let (length, is_valid) = escape(json.get(start..).unwrap_or_default());
        at = start + length;
        if !is_valid {
            repaired.push_str(json.get(copied..start).unwrap_or_default());
            repaired.push_str("\\ufffd");
            copied = at;
        }
    }
    if copied == 0 {
        return Cow::Borrowed(json);
    }
    repaired.push_str(json.get(copied..).unwrap_or_default());
    Cow::Owned(repaired)
}

/// The length of the escape at the start of `text`, and whether it stands for a character.
fn escape(text: &str) -> (usize, bool) {
    match code_unit(text) {
        None => (2, true),
        Some(0 | 0xDC00..=0xDFFF) => (6, false),
        Some(0xD800..=0xDBFF) => match text.get(6..).and_then(code_unit) {
            Some(0xDC00..=0xDFFF) => (12, true),
            _ => (6, false),
        },
        Some(_) => (6, true),
    }
}

/// The value of a `\uXXXX` escape at the start of `text`.
fn code_unit(text: &str) -> Option<u16> {
    let digits = text.strip_prefix("\\u")?.get(..4)?;
    u16::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_that_no_database_can_hold_become_texts() {
        let quote = |json: &str| quote_huge_numbers(json).into_owned();
        for fine in [
            r#"{"a":-12.5e+007,"b":[1e999,true],"c":"1e400000"}"#,
            r#"["\"1e400000",null]"#,
        ] {
            assert_eq!(quote(fine), fine);
        }
        assert_eq!(
            quote(r#"{"é":1e400000,"b":[-1E-10000,2]}"#),
            r#"{"é":"1e400000","b":["-1E-10000",2]}"#
        );
        let long = "9".repeat(61);
        assert_eq!(quote(&long), format!("\"{long}\""));
    }

    #[test]
    fn escapes_without_a_character_are_replaced() {
        let repair = |json: &str| repair_escapes(json).into_owned();
        for fine in [
            r#""a\\u0000b""#,
            r#""\ud83d\ude00\n""#,
            r#""\u00e9""#,
            "\"\\",
            "\"\\u12",
        ] {
            assert_eq!(repair(fine), fine);
        }
        assert_eq!(repair(r#""a\u0000b""#), r#""a\ufffdb""#);
        assert_eq!(repair(r#""\ud83d""#), r#""\ufffd""#);
        assert_eq!(repair(r#""\ud83dx\ude00y""#), r#""\ufffdx\ufffdy""#);
        assert_eq!(repair(r#""\ud83d\ud83d\ude00""#), r#""\ufffd\ud83d\ude00""#);
    }

    #[test]
    fn fields_are_read_in_place() {
        let json = r#"{"a":"x","c":[1],"a":"y","b":null,"\u0061b":1}"#;
        let fields = Fields::read(json, &["a", "b", "ab"]).unwrap();
        assert_eq!(fields.text("a").as_deref(), Some("y"));
        assert!(fields.get("b").is_none());
        assert!(fields.is_set("ab"));
        assert!(Fields::read("[1]", &["a"]).is_none());
        let object: &RawValue = serde_json::from_str(json).unwrap();
        assert_eq!(each_item::<()>(object, |_| Ok(())), Walk::NotAnArray);
    }
}
