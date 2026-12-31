//! Turning notes into pages, a few at a time.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

use anyhow::Context as _;
use zettel_api::{FileId, ImportWarning, Inline, ItemOrdinal, PageId, TagId, UnlinkedChoice};
use zettel_db::body::FirstBody;
use zettel_db::imports::{
    ImportedComment, ImportedFile, ImportedPage, PageOutcome, PageText, PendingNote,
};
use zettel_doc::blocks::{held, links, weigh};
use zettel_import::ImportError;

use super::blocks::{WantedFile, change_files};
use super::care::Care;
use super::files::{Arrivals, Arrived};
use super::parts::Part;
use super::session::{Session, Wishes};
use super::source::Said;
use super::tally::Tally;
use super::whole::{Bounds, NoPages, Whole, divided, whole};
use crate::content::first_document_with_threads;

/// How many notes become pages in one transaction, and with how many files, bytes, blocks and links to other pages. One
/// that has more goes alone. While it is stored, others wait who make or move a page in the workspace.
pub(super) const MOST_NOTES: u16 = 25;
const MOST_FILES: usize = 100;
const MOST_BYTES: u64 = 32 << 20;
const MOST_BLOCKS: usize = 10_000;
const MOST_LINKS: usize = 10_000;

/// A note whose pages are ready but for their files.
#[derive(Debug)]
pub(super) struct Drafted {
    ordinal: ItemOrdinal,
    page: PageId,
    above: Vec<PageId>,
    /// At least one.
    pub(super) parts: Vec<Part>,
    tags: Vec<TagId>,
    outcome: PageOutcome,
    pub(super) tally: Tally,
}

impl Drafted {
    pub(super) fn files(&self) -> impl Iterator<Item = &WantedFile> {
        self.parts.iter().flat_map(|part| &part.files)
    }
}

/// Why there is no page.
#[derive(Debug, thiserror::Error)]
pub(super) enum MakeError {
    #[error(transparent)]
    Export(#[from] ImportError),
    /// The first note takes more memory than there is for it at the moment.
    #[error("there is less memory than the note takes")]
    NoRoom,
    #[error(transparent)]
    Bug(#[from] anyhow::Error),
}

/// What there is of some notes together.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Batch {
    files: usize,
    bytes: u64,
    blocks: usize,
    links: usize,
    /// What the pages take in memory until they are stored.
    memory: usize,
}

impl Batch {
    fn is_full(&self, room: usize) -> bool {
        self.files >= MOST_FILES
            || self.bytes >= MOST_BYTES
            || self.blocks >= MOST_BLOCKS
            || self.links >= MOST_LINKS
            || self.memory >= room / 3
    }

    fn add<R>(&mut self, drafted: &Drafted, session: &Session<R>) {
        self.files += drafted.files().count();
        self.bytes += drafted.files().map(|file| session.size(file)).sum::<u64>();
        for part in &drafted.parts {
            self.blocks += part.blocks.len();
            // How many pages it names.
            self.links += links(&part.blocks).pages.len();
            let body = part
                .body
                .as_ref()
                .map_or(0, |body| body.snapshot.as_bytes().len());
            // What is said about it is written with it.
            let (comments, said) = said_on(part);
            self.blocks += comments;
            self.bytes += (body + said) as u64;
            let (rows, bytes) = part.extras.properties.weight();
            self.blocks += rows;
            self.bytes += bytes as u64;
            self.memory += 3 * bytes;
            // The blocks are there twice, and are written down once more on their way to the database.
            self.memory += 3 * held(&part.blocks) + weigh(&part.blocks) / 2 + body + 3 * said;
        }
    }
}

/// How many comments there are on a page, and about how many bytes they take.
fn said_on(part: &Part) -> (usize, usize) {
    let threads = part.extras.threads.iter();
    let comments = threads.flat_map(|thread| &thread.comments);
    comments.fold((0, 0), |(count, bytes), comment| {
        let line = comment.body.as_slice().iter().map(|inline| match inline {
            Inline::Text { text, .. } => text.len(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => 0,
        });
        let line = size_of_val(comment.body.as_slice()) + line.sum::<usize>();
        (count + 1, bytes + size_of::<ImportedComment>() + line)
    })
}

impl<R> Session<R> {
    /// How large a file is.
    pub(super) fn size(&self, file: &WantedFile) -> u64 {
        file.size_in(self.export.archive())
    }
}

/// The pages of the first of these notes: as many as go well together, and at least one if there are any.
/// It ends early once nobody waits for them any more.
pub(super) fn draft_some<R: Read + Seek>(
    session: &mut Session<R>,
    wishes: &Wishes,
    next: &[PendingNote],
    (care, bounds): (Care, Bounds<'_>),
) -> Result<Vec<Drafted>, MakeError> {
    let most = match care {
        Care::None => usize::from(MOST_NOTES),
        Care::OneByOne | Care::WithoutContent => 1,
    };
    let mut some = Vec::new();
    let mut batch = Batch::default();
    for pending in next.iter().take(most) {
        let left = Bounds {
            room: bounds.room.saturating_sub(batch.memory),
            ..bounds
        };
        let drafted = match draft(session, wishes, pending, (care, left)) {
            // It has all the memory for itself the next time.
            Err(MakeError::NoRoom) if !some.is_empty() => break,
            drafted => drafted?,
        };
        batch.add(&drafted, session);
        some.push(drafted);
        if batch.is_full(bounds.room) || (bounds.is_over)() {
            break;
        }
    }
    Ok(some)
}

fn draft<R: Read + Seek>(
    session: &mut Session<R>,
    wishes: &Wishes,
    pending: &PendingNote,
    (care, bounds): (Care, Bounds<'_>),
) -> Result<Drafted, MakeError> {
    let ordinal = pending.ordinal;
    let unlinked: &[String] = match wishes.unlinked {
        UnlinkedChoice::Append => &pending.unlinked,
        UnlinkedChoice::Leave => &[],
    };
    let made = match care {
        Care::None | Care::OneByOne => whole(session, ordinal, unlinked, bounds),
        Care::WithoutContent => Err(NoPages::Unfit),
    };
    let (
        Whole {
            mut parts,
            mut tally,
            ..
        },
        outcome,
    ) = match made {
        Ok(whole) if whole.is_lost => (whole, PageOutcome::Failed),
        Ok(whole) => (whole, PageOutcome::Imported),
        Err(NoPages::Unfit) => match original(session, ordinal, unlinked, (care, bounds)) {
            Ok(original) => (original, PageOutcome::Failed),
            Err(NoPages::Export(error)) => return Err(error.into()),
            Err(error @ (NoPages::Unfit | NoPages::NoRoom)) => {
                return Err(MakeError::Bug(error.into()));
            }
        },
        Err(NoPages::NoRoom) => return Err(MakeError::NoRoom),
        Err(NoPages::Export(error)) => return Err(error.into()),
    };
    for part in &mut parts {
        if part.body.is_none() {
            part.body = Some(first_document_with_threads(&part.blocks)?);
        }
    }
    let before = pending.warnings.iter().copied();
    // How many are left out depends on which were chosen.
    let before = before.filter(|told| told.warning != ImportWarning::TagsLeftOut);
    tally.remember(&before.collect::<Vec<_>>());
    let labelled = session
        .export
        .labelled(ordinal)
        .context("a note is not in the export any more")?;
    let page = session
        .places
        .page(ordinal)
        .context("a note has no place in the import")?;
    Ok(Drafted {
        ordinal,
        page,
        above: session.places.above(ordinal, wishes.root),
        tags: wishes.tags.of(&labelled, &mut tally),
        parts,
        outcome,
        tally,
    })
}

/// The page of a note whose content cannot be on one: it has the original as a file.
fn original<R: Read + Seek>(
    session: &mut Session<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    (care, bounds): (Care, Bounds<'_>),
) -> Result<Whole, NoPages> {
    match with_original(session, ordinal, unlinked, (care, bounds)) {
        Err(NoPages::Unfit | NoPages::NoRoom) => {}
        made => return made,
    }
    // There are so many of them that no page can have them.
    let mut original = with_original(session, ordinal, &[], (care, bounds))?;
    original
        .tally
        .add(ImportWarning::FilesLeftOut, unlinked.len());
    Ok(original)
}

fn with_original<R: Read + Seek>(
    session: &mut Session<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    (care, bounds): (Care, Bounds<'_>),
) -> Result<Whole, NoPages> {
    let said = match care {
        Care::None | Care::OneByOne => Said::Kept,
        // It could be what was said about it that cannot be stored.
        Care::WithoutContent => Said::Counted,
    };
    let (export, beside) = session.split((bounds.room, session.is_all));
    let (mut draft, extras) = export.without_content(ordinal, unlinked, (said, beside))?;
    let originals = session.export.originals(ordinal, session.max_file_bytes);
    originals.begin(&mut draft);
    let mut tally = std::mem::take(&mut draft.tally);
    tally.once(ImportWarning::PageTooLarge);
    Ok(Whole {
        parts: divided(session, ordinal, (draft, extras), (&mut tally, bounds))?,
        is_lost: true,
        tally,
    })
}

/// These pages with their files, as they are to be stored.
pub(super) fn imported(
    drafted: Vec<Drafted>,
    arrivals: Arrivals,
) -> anyhow::Result<Vec<ImportedPage>> {
    let arrived = arrivals.arrived.into_iter();
    let mut arrived: HashMap<FileId, Arrived> = arrived.map(|file| (file.id, file)).collect();
    let mut pages = Vec::with_capacity(drafted.len());
    for mut note in drafted {
        let first = note.parts.first_mut();
        let properties = first.map(|part| std::mem::take(&mut part.extras.properties));
        let mut texts = Vec::with_capacity(note.parts.len());
        for part in note.parts {
            let id = part.id.unwrap_or(note.page);
            let damaged = &arrivals.damaged;
            texts.push(text(id, part, (&mut arrived, damaged), &mut note.tally)?);
        }
        let mut texts = texts.into_iter();
        pages.push(ImportedPage {
            ordinal: note.ordinal,
            above: note.above,
            text: texts.next().context("a note without a page")?,
            goes_on: texts.collect(),
            tags: note.tags,
            properties: properties.unwrap_or_default(),
            outcome: note.outcome,
            warnings: note.tally.counts(),
        });
    }
    Ok(pages)
}

/// One page, without the files whose content turned out to be damaged.
fn text(
    page: PageId,
    mut part: Part,
    (arrived, damaged): (&mut HashMap<FileId, Arrived>, &HashSet<FileId>),
    tally: &mut Tally,
) -> anyhow::Result<PageText> {
    let lost = part.files.iter().map(|file| file.id);
    let lost = lost.filter(|id| damaged.contains(id)).map(|id| (id, None));
    let lost: HashMap<FileId, Option<FileId>> = lost.collect();
    if !lost.is_empty() {
        tally.add(ImportWarning::DamagedFile, lost.len());
        change_files(&mut part.blocks, &lost);
        part.body = Some(first_document_with_threads(&part.blocks)?);
    }
    let mut files = Vec::with_capacity(part.files.len());
    for file in &part.files {
        let Some(arrived) = arrived.remove(&file.id) else {
            continue;
        };
        files.push(ImportedFile {
            id: file.id,
            name: file.file_name().context("a file has no name")?,
            incoming: arrived.incoming,
            stored: arrived.stored,
        });
    }
    let body = part.body.context("a page without a document")?;
    Ok(PageText {
        page,
        title: part.title,
        icon: part.extras.icon,
        other_names: part.extras.other_names,
        times: part.extras.times,
        threads: part.extras.threads,
        links: links(body.content.blocks()).pages.into_iter().collect(),
        body: FirstBody::new(body.snapshot, &body.content)?,
        files,
    })
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
