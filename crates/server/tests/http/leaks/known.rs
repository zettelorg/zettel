//! What an answer may name, and how a test finds that in a text.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use serde_json::Value;
use uuid::Uuid;

use super::archives;
use crate::support::Answer;

/// Everything that an answer to somebody may name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub(super) ids: BTreeSet<Uuid>,
    /// Titles of pages and names of spaces.
    pub(super) marks: BTreeSet<String>,
}

impl Known {
    pub(super) fn and(mut self, other: Self) -> Self {
        self.ids.extend(other.ids);
        self.marks.extend(other.marks);
        self
    }

    pub(super) fn is_within(&self, other: &Self) -> bool {
        self.ids.is_subset(&other.ids) && self.marks.is_subset(&other.marks)
    }
}

/// What each kind of mark begins with. A number and a dot follow.
pub(super) const MARKS: [&str; 15] = [
    "SECRET-", "TEXT-", "LINK-", "TOKEN-", "OLD-", "ROOM-", "FILE-", "TAG-", "ZIP-", "NOTE-",
    "SAID-", "PROP-", "OPTION-", "VIEW-", "CELL-",
];

/// Where each of [`MARKS`] stands in a text: its beginning and its end. In one go for all of them: this reads everything that
/// anybody is told.
pub(super) fn beginnings(text: &str) -> impl Iterator<Item = (usize, usize)> {
    text.match_indices('-').filter_map(|(hyphen, _)| {
        let word = &text[..=hyphen];
        // Most of them are in ids.
        let is_after_a_word = text.as_bytes()[..hyphen]
            .last()
            .is_some_and(u8::is_ascii_uppercase);
        let mark = is_after_a_word.then(|| MARKS.iter().find(|mark| word.ends_with(**mark)))??;
        Some((word.len() - mark.len(), word.len()))
    })
}

/// The words in a text that belong to one thing and to nothing else: `SECRET-12.`, `ROOM-3.`, `FILE-1.` and so
/// on.
pub(super) fn marks(text: &str) -> BTreeSet<String> {
    let whole = |(start, number)| {
        let end = text[number..]
            .find('.')
            .map_or(text.len(), |dot| number + dot + 1);
        text[start..end].to_owned()
    };
    beginnings(text).map(whole).collect()
}

/// Every id in a text, whatever is around it.
pub(super) fn ids_in(text: &str) -> BTreeSet<Uuid> {
    const LENGTH: usize = 36;
    /// Where the first hyphen of one is.
    const HYPHEN: usize = 8;
    text.match_indices('-')
        .filter_map(|(hyphen, _)| hyphen.checked_sub(HYPHEN))
        .filter_map(|start| Uuid::try_parse(text.get(start..start + LENGTH)?).ok())
        .collect()
}

/// Whether there is something like the secret of a link, a session or a token in a text.
pub(super) fn has_secret(text: &str) -> bool {
    const LENGTH: usize = 64;
    let is_no_digit = |byte: &u8| !(byte.is_ascii_digit() || (b'a'..=b'f').contains(byte));
    text.as_bytes()
        .split(is_no_digit)
        .any(|digits| digits.len() >= LENGTH)
}

/// A version of Markdown is as long as a secret, and so is the place where a search goes on. Neither is one.
pub(super) fn without_long_words(text: &str) -> String {
    let mut text = text.to_owned();
    for name in ["\"version\":\"", "\"next\":\""] {
        if let Some(at) = text.find(name) {
            let start = at + name.len();
            let end = text[start..].find('"').map_or(start, |end| start + end);
            text.replace_range(start..end, "");
        }
    }
    text
}

/// Fails if an answer names something that is not in `known`.
pub(super) fn names_only(known: &Known, answer: &Answer) -> Result<()> {
    names_only_text(&[known], &whole_texts(answer)?).map(drop)
}

/// An answer in which each text that a search has cut where something is marked is in one piece.
pub(super) fn whole_texts(answer: &Answer) -> Result<String> {
    fn whole(value: Value) -> Value {
        match value {
            Value::Array(parts) if parts.iter().any(|part| part["emphasis"].is_string()) => {
                let texts = parts.iter().filter_map(|part| part["text"].as_str());
                texts.collect::<String>().into()
            }
            Value::Array(items) => items.into_iter().map(whole).collect(),
            Value::Object(fields) => {
                let fields = fields.into_iter().map(|(name, value)| (name, whole(value)));
                Value::Object(fields.collect())
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value,
        }
    }
    Ok(match serde_json::from_slice(&answer.body) {
        Ok(json) => whole(json).to_string(),
        Err(_) => match archives::text(&answer.body)? {
            Some(export) => export,
            // The bytes of a file, or nothing.
            None => std::str::from_utf8(&answer.body)?.to_owned(),
        },
    })
}

/// Fails if a text names something that is in none of `known`. What it names of the marks is returned.
pub(super) fn names_only_text(known: &[&Known], text: &str) -> Result<BTreeSet<String>> {
    let (marks, ids) = (marks(text), ids_in(text));
    let is_new = |mark: &&String| known.iter().all(|known| !known.marks.contains(*mark));
    let titles: Vec<_> = marks.iter().filter(is_new).collect();
    ensure!(titles.is_empty(), "it has the titles {titles:?}: {text}");
    let is_new = |id: &&Uuid| known.iter().all(|known| !known.ids.contains(*id));
    let ids: Vec<_> = ids.iter().filter(is_new).collect();
    ensure!(ids.is_empty(), "it has the ids {ids:?}: {text}");
    Ok(marks)
}

#[test]
fn what_belongs_to_one_thing_is_found_wherever_it_is() {
    let (one, other) = (Uuid::now_v7(), Uuid::now_v7());
    let text = format!("é{one}-{other}SECRET-12.OLD-3. xTEXT-4.é ROOM-, NOTE-5");
    assert_eq!(ids_in(&text), BTreeSet::from([one, other]));
    let words = ["SECRET-12.", "OLD-3.", "TEXT-4.", "ROOM-, NOTE-5", "NOTE-5"];
    assert_eq!(marks(&text), words.map(str::to_owned).into());
    assert_eq!(
        (ids_in("-"), marks("-")),
        (BTreeSet::new(), BTreeSet::new())
    );
    let secret = "0a".repeat(32);
    assert!(has_secret(&format!("x{secret}")) && has_secret(&format!("{secret}1x")));
    assert!(!has_secret(&secret[1..]) && !has_secret(&secret.replace("a0", "a-0")));
}
