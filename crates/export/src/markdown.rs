//! A page as a Markdown file: what other programs read at its top, then the blocks as the one renderer of
//! Markdown writes them, with links that lead to the files beside it.

use std::io;

use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter};
use zettel_doc::markdown::{RenderError, render_at};

use crate::page::PageDoc;
use crate::sidecar::PageContent;

/// In place of content that could not be read.
pub(crate) const DAMAGED: &str =
    "The content of this page could not be read when it was exported.\n";

/// The file of a page.
///
/// # Errors
///
/// When the Markdown would be too long. The blocks are in the file for Zettel then.
pub fn page(doc: &PageDoc<'_>) -> Result<String, RenderError> {
    let mut out = front_matter(doc);
    match &doc.record.content {
        PageContent::Whole { blocks } => {
            out.push_str(&render_at(blocks, doc.names, doc.places)?.markdown);
        }
        PageContent::Damaged => out.push_str(DAMAGED),
    }
    Ok(out)
}

/// The same with a note for its content.
#[must_use]
pub fn page_with_note(doc: &PageDoc<'_>, note: &str) -> String {
    let mut out = front_matter(doc);
    out.push_str(note);
    out.push('\n');
    out
}

/// What Obsidian, Hugo and others call front matter: YAML between two lines of dashes. Every value is written as
/// JSON, which YAML reads as the same value, so a title is never taken for a number, a date or a list.
///
/// A program that does not know front matter reads these lines as Markdown, where a title could be HTML or a
/// link. So no text in them has a character that begins either, nor one that YAML does not take: see [`Plain`].
fn front_matter(doc: &PageDoc<'_>) -> String {
    let record = doc.record;
    let mut out = String::from("---\n");
    field(&mut out, "title", &record.title);
    if let Some(icon) = &record.icon {
        field(&mut out, "icon", icon);
    }
    if !record.other_names.is_empty() {
        field(&mut out, "aliases", &record.other_names);
    }
    if !doc.tags.is_empty() {
        let names: Vec<_> = doc.tags.iter().map(|tag| &tag.name).collect();
        field(&mut out, "tags", &names);
    }
    field(&mut out, "created", &record.created_at);
    field(&mut out, "updated", &record.updated_at);
    out.push_str("---\n\n");
    out
}

fn field(out: &mut String, name: &'static str, value: &impl Serialize) {
    let mut json = serde_json::Serializer::with_formatter(Vec::new(), Plain(CompactFormatter));
    // Texts, lists of texts and times are always JSON, and JSON is always text.
    let written = value.serialize(&mut json).ok();
    if let Some(json) = written.and_then(|()| String::from_utf8(json.into_inner()).ok()) {
        out.push_str(name);
        out.push_str(": ");
        out.push_str(&json);
        out.push('\n');
    }
}

/// JSON in which every text is one that YAML reads as the same text, and in which Markdown finds nothing: each
/// character that [`by_number`] names is written by its number, `\u003c`, which JSON and YAML read as the
/// character.
struct Plain(CompactFormatter);

/// The number by which a character of a text is written, if it is not written as it is:
///
/// - `<`, `>` and `&`, with which HTML begins in Markdown, and `[` and `]`, with which a link does.
/// - What YAML 1.2 allows in no stream (`c-printable`, the first rule of its grammar): U+007F to U+009F but
///   U+0085, and U+FFFE and U+FFFF. A reader that goes by it refuses the whole top of the page for one of them.
///   JSON writes what is below U+0020 by its number itself.
/// - What a reader of YAML takes for the end of a line and makes a space of: U+0085, U+2028 and U+2029. And
///   U+FEFF, which may only begin a document, and the rest of what Unicode calls no character below U+10000.
///
/// A number has four digits in both, so only a character below U+10000 has one that both read. Each one above
/// is allowed in YAML as it is.
fn by_number(c: char) -> Option<u16> {
    let is_named = matches!(
        c,
        '<' | '>' | '&' | '[' | ']'
            | '\u{7f}'..='\u{9f}'
            | '\u{2028}' | '\u{2029}'
            | '\u{fdd0}'..='\u{fdef}'
            | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
    );
    u16::try_from(u32::from(c)).ok().filter(|_| is_named)
}

impl Formatter for Plain {
    fn write_string_fragment<W>(&mut self, writer: &mut W, fragment: &str) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        for piece in fragment.split_inclusive(|c| by_number(c).is_some()) {
            let last = piece.chars().next_back();
            match last.and_then(|last| Some((last, by_number(last)?))) {
                Some((last, number)) => {
                    let text = piece.strip_suffix(last).unwrap_or_default();
                    self.0.write_string_fragment(writer, text)?;
                    write!(writer, "\\u{number:04x}")?;
                }
                None => self.0.write_string_fragment(writer, piece)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// What a field is for a program that reads it as YAML or JSON, and what it is as a line of Markdown.
    #[test]
    fn no_text_at_the_top_of_a_page_begins_html_or_a_link() {
        let title =
            "<img src=x onerror=alert(1)> R&D [x](javascript:alert(1)) \"q\" \\ é 語 \u{1f600}";
        let tags = vec![
            "</p><script>alert(2)</script>",
            "[a]: javascript:alert(3)",
            "plain",
        ];
        let mut out = String::new();
        field(&mut out, "title", &title);
        field(&mut out, "tags", &tags);
        let lines: Vec<&str> = out.lines().collect();
        let (as_title, as_tags) = (lines[0], lines[1]);
        assert_eq!(
            as_title,
            "title: \"\\u003cimg src=x onerror=alert(1)\\u003e R\\u0026D \\u005bx\\u005d(javascript:alert(1)) \
             \\\"q\\\" \\\\ é 語 \u{1f600}\""
        );
        assert!(!out.contains(['<', '>', '&']), "{out}");
        // The brackets that are left are those of the list.
        assert_eq!(out.matches(['[', ']']).count(), 2, "{out}");
        let read = |line: &str| -> Value {
            let (_, json) = line.split_once(": ").unwrap();
            serde_json::from_str(json).unwrap()
        };
        assert_eq!(read(as_title), Value::from(title));
        assert_eq!(read(as_tags), Value::from(tags));
    }
}
