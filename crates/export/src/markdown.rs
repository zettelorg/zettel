//! A page as a Markdown file: what other programs read at its top, then the blocks as the one renderer of
//! Markdown writes them, with links that lead to the files beside it.

use serde::Serialize;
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
    // Texts, lists of texts and times are always JSON.
    if let Ok(json) = serde_json::to_string(value) {
        out.push_str(name);
        out.push_str(": ");
        out.push_str(&json);
        out.push('\n');
    }
}
