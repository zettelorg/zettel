//! What an import loses or changes, in the words of the API.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use zettel_api::{ImportSkip, ImportWarning, WarningCount, WarningText, WarningTotal};
use zettel_db::imports::NoteDetails;
use zettel_import::{ConvertedNote, Counted, CountedWarning, LossKind, SkipReason, Warning};

/// How many texts are kept of a note for each warning, and how many characters of each.
const MOST_TEXTS: usize = 20;
const MOST_CHARS: usize = 200;

/// How much of the words of a link is kept beside its address.
const MOST_WORDS: usize = 50;

/// What a link that leads nowhere says and where it led, in [`MOST_CHARS`]. Whoever repairs it needs the address, so that has the room.
/// Of a long one both ends are kept: two that stand behind the same words are still two.
fn about_link(words: &str, address: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let address = address.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = match words == address {
        true => String::new(),
        false => shortened(&words, MOST_WORDS, 0),
    };
    if words.is_empty() {
        return shortened(&address, MOST_CHARS / 2, MOST_CHARS / 2 - 1);
    }
    // The brackets, the space before them, and the sign for what is missing.
    let room = MOST_CHARS - words.chars().count() - 4;
    let address = shortened(&address, room - room / 2, room / 2);
    format!("{words} ({address})")
}

/// So many characters of the beginning and of the end, if there are more.
fn shortened(text: &str, begin: usize, end: usize) -> String {
    let count = text.chars().count();
    if count <= begin + end {
        return text.to_owned();
    }
    let begin: String = text.chars().take(begin).collect();
    let end: String = text.chars().skip(count - end).collect();
    format!("{begin}…{end}")
}

/// How often there is a reason for each warning, and what the reasons are for those about which somebody can do something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Tally {
    counts: BTreeMap<ImportWarning, u32>,
    about: BTreeMap<ImportWarning, Vec<WarningText>>,
}

/// The nearest number that goes on the wire.
pub(super) fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl Tally {
    /// All that the parser says about a note.
    pub(super) fn of(note: &ConvertedNote) -> Self {
        let mut tally = Self::default();
        let mut warnings: Vec<&CountedWarning> = note.warnings.iter().collect();
        // There is not room for the texts of all of them.
        warnings.sort_by_key(|counted| Reverse(counted.count));
        for counted in warnings {
            tally.add_counted(counted);
        }
        for link in &note.unresolved_links.items {
            let about = about_link(&link.text, &link.address);
            tally.tell(ImportWarning::LinkUnresolved, &about, 1);
        }
        tally.add(ImportWarning::LinkUnresolved, note.unresolved_links.omitted);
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
            let counted = self.counts.entry(told.warning).or_default();
            *counted = told.count.max(*counted);
        }
    }

    pub(super) fn once(&mut self, warning: ImportWarning) {
        self.add(warning, 1);
    }

    pub(super) fn add(&mut self, warning: ImportWarning, more: usize) {
        if more > 0 {
            let counted = self.counts.entry(warning).or_default();
            *counted = counted.saturating_add(count(more));
        }
    }

    pub(super) fn add_all(&mut self, other: &Self) {
        for (warning, more) in &other.counts {
            let counted = self.counts.entry(*warning).or_default();
            *counted = counted.saturating_add(*more);
        }
        for (warning, texts) in &other.about {
            for WarningText { text, count } in texts {
                self.keep(*warning, text, *count);
            }
        }
    }

    /// Counts a warning, and keeps the beginning of what it is about.
    pub(super) fn tell(&mut self, warning: ImportWarning, about: &str, times: usize) {
        self.add(warning, times);
        // A database keeps no NUL, and no line has a line break in it.
        let about = about.split(|c: char| c.is_whitespace() || c.is_control());
        let words: Vec<&str> = about.filter(|word| !word.is_empty()).collect();
        let text: String = words.join(" ").chars().take(MOST_CHARS).collect();
        if !text.is_empty() {
            self.keep(warning, &text, count(times));
        }
    }

    fn keep(&mut self, warning: ImportWarning, text: &str, times: u32) {
        let texts = self.about.entry(warning).or_default();
        if let Some(known) = texts.iter_mut().find(|known| known.text == text) {
            known.count = known.count.saturating_add(times);
        } else if texts.len() < MOST_TEXTS {
            texts.push(WarningText {
                text: text.to_owned(),
                count: times,
            });
        }
    }

    pub(super) fn add_counted(&mut self, counted: &CountedWarning) {
        match (about(&counted.warning), counted.counted) {
            (Some(about), Counted::Same) => {
                self.tell(word(&counted.warning), about, counted.count);
            }
            // It stands for others, which are about something else.
            (Some(_), Counted::Kind) | (None, Counted::Same | Counted::Kind) => {
                self.add_parsed(&counted.warning, counted.count);
            }
        }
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

    /// What the warnings are about.
    pub(super) fn details(self) -> NoteDetails {
        self.about.into_iter().collect()
    }

    pub(super) fn counts(&self) -> Vec<WarningCount> {
        let counts = self.counts.iter();
        counts
            .map(|(&warning, &count)| WarningCount { warning, count })
            .collect()
    }
}

/// What a warning is about, if it helps somebody to know it.
fn about(warning: &Warning) -> Option<&str> {
    if let Warning::LinkRemoved { address: about }
    | Warning::MissingImage { address: about }
    | Warning::MissingAttachment { address: about }
    | Warning::AddressAsText { address: about }
    | Warning::CommentRemoved { text: about } = warning
    {
        return Some(about);
    }
    None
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
        Warning::RelationMapRedrawn => ImportWarning::RelationMapRedrawn,
        Warning::RelationMapNotesGone => ImportWarning::RelationMapNotesGone,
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

#[cfg(test)]
mod tests {
    use super::*;

    const UNRESOLVED: ImportWarning = ImportWarning::LinkUnresolved;

    fn texts(tally: &Tally) -> Vec<(String, u32)> {
        let texts = tally
            .clone()
            .details()
            .into_iter()
            .flat_map(|(_, texts)| texts);
        texts.map(|it| (it.text, it.count)).collect()
    }

    #[test]
    fn the_address_of_a_link_is_kept_whatever_it_says() {
        let words = "a very long text ".repeat(40);
        let one = about_link(&words, "../Trips/Rome.html");
        assert!(
            one.starts_with("a very long text") && one.ends_with("… (../Trips/Rome.html)"),
            "{one}"
        );
        // Of two long ones behind the same words, each is there.
        let long = |end: &str| format!("https://example.org/{}{end}", "deep/".repeat(60));
        let (rome, oslo) = (
            about_link(&words, &long("rome")),
            about_link(&words, &long("oslo")),
        );
        assert!(
            rome.ends_with("/rome)") && oslo.ends_with("/oslo)"),
            "{rome} {oslo}"
        );
        for about in [
            &one,
            &rome,
            &about_link("", &long("rome")),
            &about_link(&long("a"), &long("b")),
        ] {
            assert!(about.chars().count() <= MOST_CHARS, "{about}");
        }
        let mut tally = Tally::default();
        for about in [&rome, &oslo, &rome] {
            tally.tell(ImportWarning::LinkUnresolved, about, 1);
        }
        let details = tally.details();
        let texts: Vec<_> = details[0].1.iter().map(|it| (&it.text, it.count)).collect();
        assert_eq!(texts, [(&rome, 2), (&oslo, 1)]);
        assert_eq!(about_link(" x ", "x"), "x");
        assert_eq!(about_link("Rome", "a b.html"), "Rome (a b.html)");
    }

    #[test]
    fn a_few_texts_are_kept_and_all_are_counted() {
        let mut tally = Tally::default();
        for at in 0..30 {
            tally.tell(UNRESOLVED, &format!("#{at}"), 1);
            tally.tell(UNRESOLVED, "#0", 2);
        }
        tally.tell(UNRESOLVED, " \0\n", 1);
        assert_eq!(tally.counts()[0].count, 91);
        let kept = texts(&tally);
        assert_eq!(
            (kept.len(), kept[0].clone()),
            (MOST_TEXTS, ("#0".to_owned(), 61))
        );
        // The same again, from another part of the note.
        let mut all = tally.clone();
        all.add_all(&tally);
        assert_eq!(texts(&all)[0].1, 122);
    }

    #[test]
    fn a_text_is_one_short_line() {
        let mut tally = Tally::default();
        tally.tell(
            UNRESOLVED,
            &format!("a\0\u{1b}[1m\r\n b {}", "\u{e9}".repeat(500)),
            1,
        );
        let kept = texts(&tally);
        assert!(kept[0].0.starts_with("a [1m b \u{e9}"), "{kept:?}");
        assert_eq!(kept[0].0.chars().count(), MOST_CHARS);
    }
}
