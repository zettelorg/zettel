//! Deciding which notes are imported, from the metadata and the archive's directory alone.
//!
//! No content is read for this. That way it is settled before the first note is converted, and a
//! link can be judged by whether its target will exist.

use crate::archive::{Archive, EntryState};
use crate::report::SkipReason;
use crate::tree::{BodyFormat, Note, NoteIndex, NoteTree, NoteType};

/// The title Trilium gives a protected note when it exports only a placeholder.
const PROTECTED_TITLE: &str = "[protected]";

/// Code notes that hold the data of one of Trilium's own editors, such as handwriting.
const EDITOR_DATA_MIME: &str = "application/vnd.triliumnotes.";

/// How an imported note's content is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    Html,
    Code,
    File,
    /// The source of a diagram.
    Diagram,
    /// A saved search.
    Search,
    /// The address of a page on the web, which is in a label.
    WebPage,
    /// What another note makes, which a relation leads to.
    Rendered,
    /// A drawing or the like, which has words in it.
    Drawing,
    /// Which notes belong together, and how.
    RelationMap,
}

/// The decision for every note, in the order of the tree.
#[derive(Debug)]
pub(crate) struct Plan(Vec<Result<Content, SkipReason>>);

impl Plan {
    pub(crate) fn new<R>(tree: &NoteTree, archive: &Archive<R>, max_body_bytes: u64) -> Self {
        let judge = |note| judge(note, archive, max_body_bytes);
        Self(tree.notes().iter().map(judge).collect())
    }

    pub(crate) fn get(&self, note: NoteIndex) -> Result<Content, SkipReason> {
        note.of(&self.0)
            .cloned()
            .unwrap_or(Err(SkipReason::UnsupportedType))
    }

    /// The notes that are relation maps.
    pub(crate) fn maps(&self) -> impl Iterator<Item = usize> {
        let places = self.0.iter().enumerate();
        places.filter_map(|(at, content)| matches!(content, Ok(Content::RelationMap)).then_some(at))
    }

    pub(crate) fn is_imported(&self, note: NoteIndex) -> bool {
        matches!(note.of(&self.0), Some(Ok(_)))
    }
}

fn judge<R>(note: &Note, archive: &Archive<R>, max_body_bytes: u64) -> Result<Content, SkipReason> {
    // The placeholder has neither content nor attachments, so there is nothing to import.
    if &*note.title == PROTECTED_TITLE && note.data_file.is_none() {
        return Err(SkipReason::Protected);
    }
    let content = content(note)?;
    let max_bytes = match content {
        Content::Html | Content::Code | Content::Diagram | Content::Search => max_body_bytes,
        Content::File | Content::Drawing | Content::RelationMap => u64::MAX,
        // The metadata says all that there is to say.
        Content::WebPage | Content::Rendered => return Ok(content),
    };
    let state = note
        .data_file
        .as_ref()
        .map_or(EntryState::Missing, |path| archive.state(path, max_bytes));
    match (content, state) {
        (_, EntryState::TooLarge { size }) => Err(SkipReason::ContentTooLarge { size }),
        (_, EntryState::UnknownPacking) => Err(SkipReason::UnknownPacking),
        (Content::File | Content::Drawing, EntryState::Missing) => Err(SkipReason::MissingFile),
        // A missing text is a page without content.
        (_, EntryState::Missing | EntryState::Present { .. }) => Ok(content),
    }
}

/// What the note's type says about it.
fn content(note: &Note) -> Result<Content, SkipReason> {
    match note.note_type {
        NoteType::Text | NoteType::Book => match &note.format {
            BodyFormat::Html => Ok(Content::Html),
            BodyFormat::Other(format) => Err(SkipReason::UnsupportedFormat {
                format: format.clone(),
            }),
        },
        NoteType::Code if note.mime.starts_with(EDITOR_DATA_MIME) => {
            Err(SkipReason::UnsupportedType)
        }
        NoteType::Code => Ok(Content::Code),
        NoteType::File | NoteType::Image => Ok(Content::File),
        NoteType::Mermaid => Ok(Content::Diagram),
        NoteType::Search => Ok(Content::Search),
        NoteType::WebView => Ok(Content::WebPage),
        NoteType::Render => Ok(Content::Rendered),
        NoteType::Canvas | NoteType::MindMap | NoteType::Spreadsheet => Ok(Content::Drawing),
        NoteType::RelationMap => Ok(Content::RelationMap),
        // There is nothing in them to read. Trilium makes a note map of the tree each time.
        NoteType::NoteMap
        | NoteType::Launcher
        | NoteType::Doc
        | NoteType::ContentWidget
        | NoteType::Other(_) => Err(SkipReason::UnsupportedType),
    }
}
