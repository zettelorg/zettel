//! A line of text as HTML.

use zettel_api::{BlockColor, Inline, Mark};
use zettel_doc::blocks::whole_formulas;

use crate::html::Html;
use crate::page::{PageDoc, Target};

/// Writes a line.
pub(crate) fn line(out: &mut Html, doc: &PageDoc<'_>, line: &[Inline]) {
    for inline in &whole_formulas(line.to_vec()) {
        match inline {
            Inline::Text { text, marks } => {
                let ends: Vec<_> = marks
                    .iter()
                    .filter_map(|mark| begin(out, doc, mark))
                    .collect();
                out.text(text);
                for end in ends.into_iter().rev() {
                    out.close(end);
                }
            }
            Inline::LineBreak => {
                out.void("br", &[]);
            }
            Inline::Mention { user_id, .. } => {
                out.open("span", &[("class", "mention")]);
                out.text("@").text(doc.names.person(*user_id)).close("span");
            }
            Inline::PageLink { page_id } => {
                let end = anchor(out, doc.page(*page_id));
                out.text(doc.names.page(*page_id)).close(end);
            }
        }
    }
}

/// Begins what a mark looks like, and says what ends it. A comment looks like nothing here.
fn begin(out: &mut Html, doc: &PageDoc<'_>, mark: &Mark) -> Option<&'static str> {
    let tag = match mark {
        Mark::Bold => "strong",
        Mark::Italic => "em",
        Mark::Underline => "u",
        Mark::Strike => "s",
        Mark::Code => "code",
        Mark::Link { href } => return Some(anchor(out, doc.target(href))),
        Mark::Color { text, background } => {
            let class = [("c-", text), ("bg-", background)].map(|(prefix, color)| {
                color.map(|color: BlockColor| format!("{prefix}{}", color.as_str()))
            });
            let class: Vec<String> = class.into_iter().flatten().collect();
            out.open("span", &[("class", &class.join(" "))]);
            return Some("span");
        }
        // Its source: a page on a disk has nothing that would set it.
        Mark::Math => {
            out.open("code", &[("class", "math")]);
            return Some("code");
        }
        Mark::Comment { .. } => return None,
    };
    out.open(tag, &[]);
    Some(tag)
}

/// Begins a link, and says what ends it. What leads nowhere from here is only text.
pub(crate) fn anchor(out: &mut Html, target: Target<'_>) -> &'static str {
    match target {
        Target::Page(address) => out.open("a", &[("href", address.as_str())]),
        Target::File(address) | Target::InertFile(address) => {
            out.open("a", &[("href", address.as_str()), ("download", "")])
        }
        Target::Web(href) => {
            let rel = ("rel", "noopener noreferrer");
            out.open("a", &[("href", href.as_str()), rel])
        }
        Target::Outside => {
            out.open("span", &[("class", "outside")]);
            return "span";
        }
    };
    "a"
}
