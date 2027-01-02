//! Notes of the types that only Trilium can show, and what there is to read in them.
//!
//! A page cannot draw a diagram or run a search. But nobody should lose what they have written into one, so that comes
//! as text, and says what it was.

use std::sync::Arc;

use serde::Deserialize;

use crate::convert::ConvertedNote;
use crate::document::{
    Block, CodeBlock, Document, FileRef, Inline, LinkTarget, Marks, NoteLinkText, TextBlock,
    TextKind, TextRun, flatten,
};
use crate::language::CodeLanguage;
use crate::links::{Address, Links};
use crate::report::{UnresolvedLink, UnresolvedReason};
use crate::text::shorten;
use crate::tree::{Note, NoteId, NoteType, Oddities};
use crate::warning::{CountedWarning, Warning};

fn converted(blocks: Vec<Block>, warning: Warning) -> ConvertedNote {
    ConvertedNote {
        document: Document { blocks },
        warnings: vec![CountedWarning::once(warning)],
        ..ConvertedNote::default()
    }
}

fn code(language: Option<CodeLanguage>, text: String) -> Block {
    Block::Code(CodeBlock { language, text })
}

pub(crate) fn line(text: String, link: Option<LinkTarget>) -> Vec<Inline> {
    let run = TextRun {
        text,
        marks: Marks::default(),
        link: link.map(Arc::new),
    };
    vec![Inline::Text(run)]
}

pub(crate) fn block(kind: TextKind, line: Vec<Inline>, children: Vec<Block>) -> Block {
    Block::Text(TextBlock {
        kind,
        line,
        children,
    })
}

fn said<'n>(
    note: &'n Note,
    what: impl Fn(&'n Oddities) -> &'n Option<Box<str>>,
) -> Option<&'n str> {
    what(note.oddities.as_deref()?).as_deref()
}

/// A diagram, by its source.
pub(crate) fn diagram(source: String) -> ConvertedNote {
    if source.trim().is_empty() {
        return ConvertedNote::default();
    }
    let language = CodeLanguage::from_mime("mermaid");
    converted(vec![code(language, source)], Warning::DiagramAsCode)
}

/// What a saved search asks for. Older versions of Trilium have that in the content, and newer ones in a label.
pub(crate) fn search(note: &Note, content: String) -> ConvertedNote {
    /// Whatever else there is in it has to stay as well, so there may be nothing else.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Saved {
        #[serde(rename = "searchString")]
        query: String,
    }

    let saved = serde_json::from_str::<Saved>(&content);
    let is_empty = matches!(content.trim(), "" | "{}");
    let of_content = saved.map_or(content, |saved| saved.query);
    let of_content = (!is_empty).then_some(of_content);
    let of_label = said(note, |odd| &odd.query).map(str::to_owned);
    let mut queries: Vec<String> = [of_label, of_content].into_iter().flatten().collect();
    queries.dedup();
    queries.retain(|query| !query.trim().is_empty());
    if queries.is_empty() {
        return ConvertedNote::default();
    }
    let blocks = queries.into_iter().map(|query| code(None, query));
    converted(blocks.collect(), Warning::SearchAsText)
}

/// A page on the web that a note shows.
pub(crate) fn web_page(note: &Note, links: &Links<'_>) -> ConvertedNote {
    let Some(address) = said(note, |odd| &odd.address) else {
        return ConvertedNote::default();
    };
    let link = match links.resolve(address) {
        Address::External(url) => Some(LinkTarget::External(url)),
        Address::Note { .. }
        | Address::SkippedNote(_)
        | Address::Elsewhere { .. }
        | Address::File(_)
        | Address::SamePage(_)
        | Address::MissingAttachment
        | Address::Unknown
        | Address::Unsafe => None,
    };
    let line = line(address.to_owned(), link);
    let blocks = vec![block(TextKind::Paragraph, line, Vec::new())];
    converted(blocks, Warning::WebViewAsLink)
}

/// A note that shows what another one makes: a link to that.
pub(crate) fn rendered(note: &Note, links: &Links<'_>) -> ConvertedNote {
    let Some(other) = said(note, |odd| &odd.renders) else {
        return ConvertedNote::default();
    };
    let target = NoteId::parse(other).map_or(Address::Unknown, |id| links.note(&id));
    let (text, link, reason) = match target {
        Address::Note { note, .. } => {
            let link = LinkTarget::Note {
                note: note.id.clone(),
                text: NoteLinkText::Title,
            };
            (note.title.to_string(), Some(link), None)
        }
        Address::SkippedNote(note) => {
            let reason = UnresolvedReason::TargetSkipped;
            (note.title.to_string(), None, Some(reason))
        }
        Address::Elsewhere { .. }
        | Address::File(_)
        | Address::External(_)
        | Address::SamePage(_)
        | Address::MissingAttachment
        | Address::Unknown
        | Address::Unsafe => (shorten(other), None, Some(UnresolvedReason::NotInExport)),
    };
    let blocks = vec![block(
        TextKind::Paragraph,
        line(text.clone(), link),
        Vec::new(),
    )];
    let mut converted = converted(blocks, Warning::RenderedNoteAsLink);
    if let Some(reason) = reason {
        let address = shorten(other);
        let link = UnresolvedLink {
            address,
            text,
            reason,
        };
        converted.unresolved_links.keep(link);
    }
    converted
}

/// A drawing, a mind map or a spreadsheet: the words in it that can be found, and then the original as a file.
/// `content` is empty if it is too long to be looked at.
pub(crate) fn drawing(note: &Note, content: &str, links: &Links<'_>) -> Option<ConvertedNote> {
    let original = original(note, links)?;
    let words = if note.note_type == NoteType::MindMap {
        mind_map(content)
    } else if note.note_type == NoteType::Canvas {
        canvas(content)
    } else {
        Vec::new()
    };
    let (mut blocks, _moved) = flatten(words);
    blocks.push(Block::File(original));
    Some(converted(blocks, Warning::DrawingAsText))
}

/// The content of a note as a file.
pub(crate) fn original(note: &Note, links: &Links<'_>) -> Option<Arc<FileRef>> {
    Some(Arc::new(with_ending(&*links.note_file(note)?)))
}

/// The title of the note names the file, and does not say what it is.
fn with_ending(file: &FileRef) -> FileRef {
    let ending = file.entry.file_name().rsplit_once('.');
    let ending = ending.map_or("", |(_, ending)| ending);
    let has_one = ending.is_empty() || file.name.ends_with(ending);
    FileRef {
        name: match has_one {
            true => file.name.clone(),
            false => format!("{}.{ending}", file.name),
        },
        ..file.clone()
    }
}

/// The topics of a mind map, as a list in lists. Anything that is not as expected leaves the original alone.
fn mind_map(content: &str) -> Vec<Block> {
    #[derive(Deserialize)]
    struct MindMap {
        #[serde(rename = "nodeData")]
        root: Topic,
    }

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Topic {
        topic: String,
        children: Vec<Self>,
    }

    fn item(topic: Topic) -> Block {
        let children = topic.children.into_iter().map(item).collect();
        block(TextKind::Bulleted, line(topic.topic, None), children)
    }

    // The library goes 128 levels deep, which is half as many topics.
    let map = serde_json::from_str::<MindMap>(content);
    map.map_or_else(|_other| Vec::new(), |map| vec![item(map.root)])
}

/// The texts in a drawing, in the order in which they were made.
fn canvas(content: &str) -> Vec<Block> {
    #[derive(Deserialize)]
    struct Canvas {
        elements: Vec<Element>,
    }

    #[derive(Default, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Element {
        text: Option<String>,
        /// Before it was broken into lines to fit into a shape.
        original_text: Option<String>,
        is_deleted: bool,
    }

    let Ok(canvas) = serde_json::from_str::<Canvas>(content) else {
        return Vec::new();
    };
    let elements = canvas.elements.into_iter();
    let texts = elements.filter(|element| !element.is_deleted);
    let texts = texts.filter_map(|element| element.original_text.or(element.text));
    let texts = texts.filter(|text| !text.trim().is_empty());
    texts
        .map(|text| block(TextKind::Paragraph, line(text, None), Vec::new()))
        .collect()
}
