//! What an import loses or changes, stated precisely enough to show to the user.

use std::collections::BTreeMap;
use std::fmt;
use std::mem::discriminant;

use crate::archive::{EntryPath, PathProblem};
use crate::tree::NoteId;

/// Most warnings of one note that are kept each with its detail, such as an address: hostile markup could produce any
/// number. Beyond them there is one for each kind, which counts all further ones of it.
const MAX_PER_NOTE: usize = 200;

/// Most warnings of one kind of list in a whole report.
pub(crate) const MAX_WARNINGS: usize = 10_000;

/// Something that will differ from the original, or was wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Warning {
    /// An item of the tree is not an object.
    MalformedEntry,
    /// The `children` of an entry are not a list, so whatever they were is not imported.
    MalformedChildren,
    /// Attributes without a type or name. They are kept in the raw metadata only.
    MalformedAttributes {
        /// How many.
        count: usize,
    },
    /// Attachments without a usable id. They are kept in the raw metadata only.
    MalformedAttachments {
        /// How many.
        count: usize,
    },
    /// A title or prefix is over [`crate::Limits::max_title_chars`] and was cut. The full title
    /// of a text note stays in its content, as a heading.
    TitleShortened,
    /// Control characters in a title or prefix, such as a line break, were replaced by spaces.
    TitleCleaned,
    /// A MIME type is too long to be one, and is ignored.
    InvalidMimeType,
    /// An attachment's file already belongs to something else, so the attachment has none.
    SharedFile {
        /// The file.
        name: String,
    },
    /// The metadata names a file with an unusable name.
    InvalidFileName {
        /// The name.
        name: String,
        /// What is wrong with it.
        problem: PathProblem,
    },
    /// The note's content has an unusable name, so the page is empty.
    UnusableFile {
        /// The name.
        name: String,
    },
    /// The archive lacks a file that the metadata names.
    MissingFile {
        /// The file.
        path: EntryPath,
    },
    /// The export has more levels of notes than an import takes over, so this note moves up to the deepest one.
    NestedTooDeep,
    /// The entry above this one cannot be imported as a note, so this one moves up.
    ParentUnusable {
        /// The title of that entry.
        title: String,
    },
    /// The note showed its children in a layout such as a table or board; it becomes a page.
    CollectionLayoutLost {
        /// Trilium's name for the layout.
        view: String,
    },
    /// The content is damaged in the archive, so the page is empty.
    DamagedContent,
    /// The content is not UTF-8; undecodable bytes were replaced.
    InvalidUtf8,
    /// The markup is too deep, too large or too odd to convert, so only its text, addresses and
    /// alternative texts were kept.
    MarkupTooComplex,
    /// Blocks nested more than 32 deep were moved up to that level.
    NestingFlattened,
    /// An element without a counterpart; its text was kept.
    UnsupportedElement {
        /// The element's name.
        element: String,
    },
    /// Formatting without a counterpart; its text was kept.
    FormattingLost {
        /// What was lost, such as `sub` or `font-size`.
        formatting: String,
    },
    /// Columns, tabs or a similar layout; the content was kept in reading order.
    LayoutLost {
        /// The layout's class name.
        layout: String,
    },
    /// A script or stylesheet, removed.
    ActiveContentRemoved {
        /// The element's name.
        element: String,
    },
    /// A comment or other hidden text in the markup, removed.
    CommentRemoved {
        /// The start of its text.
        text: String,
    },
    /// An admonition of an unknown kind, imported as a note.
    UnknownCallout {
        /// Its class names.
        class: String,
    },
    /// A to-do state other than open and done.
    CustomTaskState {
        /// Trilium's name for the state.
        state: String,
    },
    /// A formula, kept as its TeX source.
    FormulaAsText,
    /// A Mermaid diagram, kept as its source.
    DiagramAsCode,
    /// A code note that Trilium ran, such as a widget. Its source is kept and does nothing here.
    ScriptAsCode,
    /// A saved search, of which there is what it asks for.
    SearchAsText,
    /// A web view, of which there is the address.
    WebViewAsLink,
    /// A note that shows what another one makes, imported as a link to that.
    RenderedNoteAsLink,
    /// A drawing, a mind map or a spreadsheet: its words, and the original as a file.
    DrawingAsText,
    /// A relation map, of which there is a diagram that is drawn anew and a list of links.
    RelationMapRedrawn,
    /// A note on a relation map that the export does not have: Trilium keeps the ids of deleted ones.
    RelationMapNotesGone,
    /// Another note shown inline, imported as a link to it.
    IncludedNoteAsLink {
        /// The included note.
        note: NoteId,
    },
    /// Embedded media, imported as a link.
    EmbedAsLink {
        /// The address.
        address: String,
    },
    /// An image that shows another note, such as a drawing, imported as a link to it.
    NoteImageAsLink {
        /// The note it shows.
        note: NoteId,
    },
    /// An image that is not in the archive, or whose format is not safe to embed.
    MissingImage {
        /// Its address.
        address: String,
    },
    /// A drawing inside the markup, removed. Its text was kept.
    DrawingRemoved,
    /// A file, picture or video that was written into the markup itself, removed.
    EmbeddedDataRemoved {
        /// What it claimed to be, such as `data:video/mp4;base64`.
        header: String,
    },
    /// A link to an attachment whose content is not in the archive; its text was kept.
    MissingAttachment {
        /// The address.
        address: String,
    },
    /// The state of a checkbox that is not a to-do item.
    CheckboxLost,
    /// A link whose address is not safe or not understood; its text was kept.
    LinkRemoved {
        /// The address.
        address: String,
    },
    /// A link whose address a page cannot have, such as one of a file on somebody's computer. The address is in the
    /// text.
    AddressAsText {
        /// The address.
        address: String,
    },
    /// A link in code, which has no links. It follows the code, and the code is unchanged.
    LinkInCode,
    /// A link to a place inside a page: it leads to the page, or is plain text if it was the same
    /// page.
    AnchorLost,
    /// The metadata of the note has more warnings than are worth listing.
    Truncated,
}

/// Content that the page lacks, as opposed to formatting that looks different.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentLoss {
    /// What was lost.
    pub kind: LossKind,
    /// How much of it.
    pub count: usize,
}

impl ContentLoss {
    /// Adds a loss to a list that has each kind once.
    pub(crate) fn add(losses: &mut Vec<Self>, kind: LossKind, count: usize) {
        if count == 0 {
            return;
        }
        match losses.iter_mut().find(|loss| loss.kind == kind) {
            Some(loss) => loss.count += count,
            None => losses.push(Self { kind, count }),
        }
    }
}

/// The kinds of [`ContentLoss`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LossKind {
    /// The note's whole content: it is damaged in the archive.
    DamagedContent,
    /// The note's whole content: the archive does not have it.
    MissingContent,
    /// Characters that could not be decoded.
    UndecodableText,
    /// Everything but the text, because the markup is too complex.
    Structure,
    /// Images.
    Images,
    /// Comments in the markup.
    HiddenText,
    /// Files, videos and the like that were written into the markup itself. If the markup was too
    /// complex, pictures too.
    EmbeddedFiles,
    /// The note's own attachments: the archive lacks their content, or they have no id.
    Attachments,
    /// Links to attachments, of any note, whose content the archive lacks.
    LinkedFiles,
    /// Checkboxes outside of to-do items.
    FormValues,
    /// Addresses of links that are not safe to keep. Links to notes that are not imported are in the
    /// list of unresolved links instead.
    Addresses,
    /// Scripts and stylesheets.
    ActiveContent,
    /// The end of a title that is too long, unless the full title is in the page as a heading.
    Title,
    /// The notes below this one: the metadata has something else in their place.
    Children,
    /// Entries of the note tree. They belong to the export, not to one note.
    TreeEntries,
}

/// A warning, and the note it is about; `None` if it concerns the export as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteWarning {
    /// The note.
    pub note: Option<NoteId>,
    /// The warning.
    pub warning: Warning,
}

/// A warning, and how many times it applies within one note.
///
/// A note can have more different ones than are worth keeping. The first of each kind then stands for all further ones
/// of it, whatever their details are, so the numbers of a kind add up to how many there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountedWarning {
    /// The warning.
    pub warning: Warning,
    /// How often.
    pub count: usize,
    /// What was counted.
    pub counted: Counted,
}

/// What a [`CountedWarning`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counted {
    /// This warning alone, with its details.
    Same,
    /// All further ones of its kind, whatever their details are. It is only the first of them.
    Kind,
}

impl CountedWarning {
    pub(crate) fn once(warning: Warning) -> Self {
        Self {
            warning,
            count: 1,
            counted: Counted::Same,
        }
    }
}

/// Collects one note's warnings, merging repeats.
#[derive(Debug, Default)]
pub(crate) struct Warnings {
    counts: BTreeMap<Warning, usize>,
    /// What came when that was full: one for each kind.
    further: Vec<CountedWarning>,
    /// What the warnings say about lost content, added up: several kinds of them can be about one kind of loss.
    losses: BTreeMap<LossKind, usize>,
}

impl Warnings {
    pub(crate) fn add(&mut self, warning: Warning) {
        if let Some(kind) = warning.loss() {
            *self.losses.entry(kind).or_insert(0) += 1;
        }
        let is_full = self.counts.len() >= MAX_PER_NOTE && !self.counts.contains_key(&warning);
        if is_full {
            self.add_to_kind(warning);
        } else {
            *self.counts.entry(warning).or_insert(0) += 1;
        }
    }

    fn add_to_kind(&mut self, warning: Warning) {
        let kind = discriminant(&warning);
        let mut known = self.further.iter_mut();
        match known.find(|it| discriminant(&it.warning) == kind) {
            Some(known) => known.count += 1,
            None => self.further.push(CountedWarning {
                counted: Counted::Kind,
                ..CountedWarning::once(warning)
            }),
        }
    }

    /// The warnings, and what they say about lost content.
    pub(crate) fn into_lists(self) -> (Vec<CountedWarning>, Vec<ContentLoss>) {
        let warnings = self
            .counts
            .into_iter()
            .map(|(warning, count)| CountedWarning {
                warning,
                count,
                counted: Counted::Same,
            })
            .chain(self.further)
            .collect();
        let losses = self
            .losses
            .into_iter()
            .map(|(kind, count)| ContentLoss { kind, count })
            .collect();
        (warnings, losses)
    }
}

impl Warning {
    /// The content that is lost, if this is about content.
    #[must_use]
    pub fn loss(&self) -> Option<LossKind> {
        match self {
            Self::DamagedContent => Some(LossKind::DamagedContent),
            Self::MissingFile { .. } | Self::UnusableFile { .. } => Some(LossKind::MissingContent),
            Self::InvalidUtf8 => Some(LossKind::UndecodableText),
            Self::MarkupTooComplex => Some(LossKind::Structure),
            Self::MissingImage { .. } | Self::DrawingRemoved => Some(LossKind::Images),
            Self::EmbeddedDataRemoved { .. } => Some(LossKind::EmbeddedFiles),
            Self::MissingAttachment { .. } => Some(LossKind::LinkedFiles),
            Self::CheckboxLost => Some(LossKind::FormValues),
            Self::LinkRemoved { .. } => Some(LossKind::Addresses),
            Self::ActiveContentRemoved { .. } => Some(LossKind::ActiveContent),
            Self::CommentRemoved { .. } => Some(LossKind::HiddenText),
            Self::MalformedEntry | Self::MalformedChildren => Some(LossKind::TreeEntries),
            Self::MalformedAttributes { .. }
            | Self::MalformedAttachments { .. }
            | Self::TitleShortened
            | Self::TitleCleaned
            | Self::InvalidMimeType
            | Self::SharedFile { .. }
            | Self::InvalidFileName { .. }
            | Self::ParentUnusable { .. }
            | Self::NestedTooDeep
            | Self::CollectionLayoutLost { .. }
            | Self::NestingFlattened
            | Self::UnsupportedElement { .. }
            | Self::FormattingLost { .. }
            | Self::LayoutLost { .. }
            | Self::UnknownCallout { .. }
            | Self::CustomTaskState { .. }
            | Self::FormulaAsText
            | Self::DiagramAsCode
            | Self::ScriptAsCode
            | Self::SearchAsText
            | Self::WebViewAsLink
            | Self::RenderedNoteAsLink
            | Self::DrawingAsText
            | Self::RelationMapRedrawn
            | Self::RelationMapNotesGone
            | Self::IncludedNoteAsLink { .. }
            | Self::EmbedAsLink { .. }
            | Self::NoteImageAsLink { .. }
            | Self::AddressAsText { .. }
            | Self::LinkInCode
            | Self::AnchorLost
            | Self::Truncated => None,
        }
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedEntry => f.write_str("an entry of the tree is malformed"),
            Self::MalformedChildren => f.write_str("the list of notes below it is malformed"),
            Self::MalformedAttributes { count } => write!(f, "malformed attributes: {count}"),
            Self::MalformedAttachments { count } => write!(f, "malformed attachments: {count}"),
            Self::TitleShortened => f.write_str("a title was shortened"),
            Self::TitleCleaned => f.write_str("a title had control characters"),
            Self::InvalidMimeType => f.write_str("a MIME type is not valid"),
            Self::SharedFile { name } => write!(f, "`{name}` already belongs to something else"),
            Self::InvalidFileName { name, problem } => {
                write!(f, "unusable file name `{name}`: {problem}")
            }
            Self::UnusableFile { name } => write!(f, "the content has the unusable name `{name}`"),
            Self::MissingFile { path } => write!(f, "`{path}` is not in the archive"),
            Self::ParentUnusable { title } => {
                write!(f, "its parent `{title}` cannot be imported, so it moves up")
            }
            Self::NestedTooDeep => f.write_str("it is too many levels deep, so it moves up"),
            Self::CollectionLayoutLost { view } => write!(f, "the `{view}` layout is lost"),
            Self::DamagedContent => f.write_str("the content is damaged in the archive"),
            Self::InvalidUtf8 => f.write_str("the content has undecodable characters"),
            Self::MarkupTooComplex => f.write_str("only the text was kept: markup too complex"),
            Self::NestingFlattened => f.write_str("very deep nesting was flattened"),
            Self::UnsupportedElement { element } => write!(f, "`{element}` is not supported"),
            Self::FormattingLost { formatting } => write!(f, "`{formatting}` formatting is lost"),
            Self::LayoutLost { layout } => write!(f, "the `{layout}` layout is lost"),
            Self::ActiveContentRemoved { element } => write!(f, "`{element}` was removed"),
            Self::CommentRemoved { text } => write!(f, "the hidden text `{text}` was removed"),
            Self::UnknownCallout { class } => write!(f, "unknown callout `{class}`"),
            Self::CustomTaskState { state } => write!(f, "`{state}` is not a standard to-do state"),
            Self::DiagramAsCode => f.write_str("a diagram was kept as its source"),
            Self::ScriptAsCode => f.write_str("a script of Trilium was kept as its source"),
            Self::SearchAsText => f.write_str("a saved search was kept as text"),
            Self::WebViewAsLink => f.write_str("a web view became a link"),
            Self::RenderedNoteAsLink => f.write_str("what another note renders became a link"),
            Self::RelationMapRedrawn => f.write_str("a relation map was drawn anew"),
            Self::RelationMapNotesGone => f.write_str("a note on a relation map is gone"),
            Self::DrawingAsText => f.write_str("a drawing was kept as its words and a file"),
            Self::FormulaAsText => f.write_str("a formula was kept as source text"),
            Self::IncludedNoteAsLink { note } => write!(f, "included note `{note}` became a link"),
            Self::EmbedAsLink { address } => write!(f, "embedded `{address}` became a link"),
            Self::NoteImageAsLink { note } => write!(f, "image of note `{note}` became a link"),
            Self::MissingImage { address } => write!(f, "image `{address}` is missing"),
            Self::DrawingRemoved => f.write_str("a drawing was removed"),
            Self::EmbeddedDataRemoved { header } => write!(f, "embedded `{header}` was removed"),
            Self::MissingAttachment { address } => {
                write!(
                    f,
                    "the attachment `{address}` has no content in the archive"
                )
            }
            Self::CheckboxLost => f.write_str("the state of a checkbox is lost"),
            Self::LinkRemoved { address } => write!(f, "link to `{address}` was removed"),
            Self::AddressAsText { address } => write!(f, "the address `{address}` became text"),
            Self::LinkInCode => f.write_str("a link in code follows the code"),
            Self::AnchorLost => f.write_str("a link into a page lost its exact target"),
            Self::Truncated => f.write_str("further warnings were left out"),
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn warning() -> impl Strategy<Value = Warning> {
        (0..6_u8, 0..400_u32).prop_map(|(kind, detail)| {
            let detail = detail.to_string();
            match kind {
                0 => Warning::LinkRemoved { address: detail },
                1 => Warning::MissingImage { address: detail },
                2 => Warning::CommentRemoved { text: detail },
                3 => Warning::UnsupportedElement { element: detail },
                4 => Warning::AnchorLost,
                _ => Warning::LinkInCode,
            }
        })
    }

    /// How many of each kind there are, by one of them without what it is about.
    fn by_kind<'a>(all: impl Iterator<Item = (&'a Warning, usize)>) -> Vec<usize> {
        let mut kinds = [
            Warning::LinkRemoved {
                address: String::new(),
            },
            Warning::MissingImage {
                address: String::new(),
            },
            Warning::CommentRemoved {
                text: String::new(),
            },
            Warning::UnsupportedElement {
                element: String::new(),
            },
            Warning::AnchorLost,
            Warning::LinkInCode,
        ]
        .map(|kind| (discriminant(&kind), 0));
        for (warning, count) in all {
            for (kind, counted) in &mut kinds {
                if *kind == discriminant(warning) {
                    *counted += count;
                }
            }
        }
        kinds.into_iter().map(|(_, counted)| counted).collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn each_kind_has_its_number_and_the_list_is_bounded(
            all in prop::collection::vec(warning(), 0..1500),
        ) {
            let mut warnings = Warnings::default();
            for warning in &all {
                warnings.add(warning.clone());
            }
            let (listed, losses) = warnings.into_lists();
            let added = by_kind(all.iter().map(|warning| (warning, 1)));
            prop_assert_eq!(by_kind(listed.iter().map(|it| (&it.warning, it.count))), added);
            let of_kinds = listed.iter().filter(|it| it.counted == Counted::Kind).count();
            prop_assert!(listed.len() - of_kinds <= MAX_PER_NOTE && of_kinds <= 6);
            let lost: usize = losses.iter().map(|loss| loss.count).sum();
            prop_assert_eq!(lost, all.iter().filter(|it| it.loss().is_some()).count());
        }
    }
}
