//! What an import loses or changes, in the words of the API.

use std::collections::BTreeMap;

use zettel_api::{ImportSkip, ImportWarning, WarningCount, WarningTotal};
use zettel_import::{ConvertedNote, CountedWarning, LossKind, SkipReason, Warning};

/// How often there is a reason for each warning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Tally(BTreeMap<ImportWarning, u32>);

/// The nearest number that goes on the wire.
pub(super) fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl Tally {
    /// All that the parser says about a note.
    pub(super) fn of(note: &ConvertedNote) -> Self {
        let mut tally = Self::default();
        for counted in &note.warnings {
            tally.add_counted(counted);
        }
        tally.add(ImportWarning::LinkUnresolved, note.unresolved_links.total());
        // The only loss without a warning of its own.
        let attachments = note.losses.iter();
        let attachments = attachments.filter(|loss| loss.kind == LossKind::Attachments);
        let attachments = attachments.map(|loss| loss.count).sum();
        tally.add(ImportWarning::AttachmentWithoutContent, attachments);
        tally
    }

    /// Takes over what was found out before about the same note. What is in both is one thing.
    pub(super) fn remember(&mut self, before: &[WarningCount]) {
        for told in before {
            let counted = self.0.entry(told.warning).or_default();
            *counted = told.count.max(*counted);
        }
    }

    pub(super) fn once(&mut self, warning: ImportWarning) {
        self.add(warning, 1);
    }

    pub(super) fn add(&mut self, warning: ImportWarning, more: usize) {
        if more > 0 {
            let counted = self.0.entry(warning).or_default();
            *counted = counted.saturating_add(count(more));
        }
    }

    pub(super) fn add_all(&mut self, other: &Self) {
        for (warning, more) in &other.0 {
            let counted = self.0.entry(*warning).or_default();
            *counted = counted.saturating_add(*more);
        }
    }

    pub(super) fn add_counted(&mut self, counted: &CountedWarning) {
        self.add_parsed(&counted.warning, counted.count);
    }

    pub(super) fn add_parsed(&mut self, warning: &Warning, times: usize) {
        let each = if let Warning::MalformedAttributes { count }
        | Warning::MalformedAttachments { count } = warning
        {
            *count
        } else {
            1
        };
        self.add(word(warning), times.saturating_mul(each));
    }

    /// What was found out before.
    pub(super) fn from_counts(counts: &[WarningCount]) -> Self {
        let mut tally = Self::default();
        tally.remember(counts);
        tally
    }

    /// The same as part of a report, for what is about so many notes.
    pub(super) fn totals(&self, notes: u32) -> Vec<WarningTotal> {
        let counts = self.counts().into_iter();
        let totals = counts.map(|WarningCount { warning, count }| WarningTotal {
            warning,
            count,
            notes,
        });
        totals.collect()
    }

    pub(super) fn counts(&self) -> Vec<WarningCount> {
        let counts = self.0.iter();
        counts
            .map(|(&warning, &count)| WarningCount { warning, count })
            .collect()
    }
}

fn word(warning: &Warning) -> ImportWarning {
    match warning {
        Warning::MalformedEntry => ImportWarning::MalformedEntry,
        Warning::MalformedChildren => ImportWarning::MalformedChildren,
        Warning::MalformedAttributes { .. } => ImportWarning::MalformedAttributes,
        Warning::MalformedAttachments { .. } => ImportWarning::MalformedAttachments,
        Warning::TitleShortened => ImportWarning::TitleShortened,
        Warning::TitleCleaned => ImportWarning::TitleCleaned,
        Warning::InvalidMimeType => ImportWarning::InvalidMimeType,
        Warning::SharedFile { .. } => ImportWarning::SharedFile,
        Warning::InvalidFileName { .. } => ImportWarning::InvalidFileName,
        Warning::UnusableFile { .. } => ImportWarning::UnusableFile,
        Warning::MissingFile { .. } => ImportWarning::MissingFile,
        Warning::NestedTooDeep => ImportWarning::NestedTooDeep,
        Warning::ParentUnusable { .. } => ImportWarning::ParentUnusable,
        Warning::CollectionLayoutLost { .. } => ImportWarning::CollectionLayoutLost,
        Warning::DamagedContent => ImportWarning::DamagedContent,
        Warning::InvalidUtf8 => ImportWarning::InvalidUtf8,
        Warning::MarkupTooComplex => ImportWarning::MarkupTooComplex,
        Warning::NestingFlattened => ImportWarning::NestingFlattened,
        Warning::UnsupportedElement { .. } => ImportWarning::UnsupportedElement,
        Warning::FormattingLost { .. } => ImportWarning::FormattingLost,
        Warning::LayoutLost { .. } => ImportWarning::LayoutLost,
        Warning::ActiveContentRemoved { .. } => ImportWarning::ActiveContentRemoved,
        Warning::CommentRemoved { .. } => ImportWarning::CommentRemoved,
        Warning::UnknownCallout { .. } => ImportWarning::UnknownCallout,
        Warning::CustomTaskState { .. } => ImportWarning::CustomTaskState,
        Warning::FormulaAsText => ImportWarning::FormulaAsText,
        Warning::DiagramAsCode => ImportWarning::DiagramAsCode,
        Warning::ScriptAsCode => ImportWarning::ScriptAsCode,
        Warning::SearchAsText => ImportWarning::SearchAsText,
        Warning::WebViewAsLink => ImportWarning::WebViewAsLink,
        Warning::RenderedNoteAsLink => ImportWarning::RenderedNoteAsLink,
        Warning::DrawingAsText => ImportWarning::DrawingAsText,
        Warning::IncludedNoteAsLink { .. } => ImportWarning::IncludedNoteAsLink,
        Warning::EmbedAsLink { .. } => ImportWarning::EmbedAsLink,
        Warning::NoteImageAsLink { .. } => ImportWarning::NoteImageAsLink,
        Warning::MissingImage { .. } => ImportWarning::MissingImage,
        Warning::DrawingRemoved => ImportWarning::DrawingRemoved,
        Warning::EmbeddedDataRemoved { .. } => ImportWarning::EmbeddedDataRemoved,
        Warning::MissingAttachment { .. } => ImportWarning::MissingAttachment,
        Warning::CheckboxLost => ImportWarning::CheckboxLost,
        Warning::LinkRemoved { .. } => ImportWarning::LinkRemoved,
        Warning::AddressAsText { .. } => ImportWarning::AddressAsText,
        Warning::LinkInCode => ImportWarning::LinkInCode,
        Warning::AnchorLost => ImportWarning::AnchorLost,
        Warning::Truncated => ImportWarning::Truncated,
    }
}

pub(super) fn skip(reason: &SkipReason) -> ImportSkip {
    match reason {
        SkipReason::UnsupportedType => ImportSkip::UnsupportedType,
        SkipReason::Protected => ImportSkip::Protected,
        SkipReason::UnsupportedFormat { .. } => ImportSkip::UnsupportedFormat,
        SkipReason::MissingFile => ImportSkip::MissingFile,
        SkipReason::ContentTooLarge { .. } => ImportSkip::TooLarge,
        SkipReason::UnknownPacking => ImportSkip::UnknownPacking,
    }
}
