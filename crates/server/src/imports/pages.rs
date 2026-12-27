//! Turning notes into pages, a few at a time.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

use anyhow::Context as _;
use zettel_api::{
    Block, FileId, ImportWarning, ItemOrdinal, PageId, PageTitle, TagId, UnlinkedChoice,
};
use zettel_db::body::{FirstBody, NewBody, PageContent};
use zettel_db::imports::{ImportedFile, ImportedPage, PageOutcome, PageText, PendingNote};
use zettel_doc::blocks::{held, links, read, seed, weigh};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::schema::engine_config;
use zettel_import::{Document, ImportError, Note};

use super::blocks::{FileContent, Unfit, WantedFile, change_files, page};
use super::care::Care;
use super::files::{Arrivals, Arrived};
use super::parts::{Part, parts};
use super::session::{Session, Wishes};
use super::tally::Tally;
use super::whole::{Bounds, NoPages, Whole, around, chosen, space, surroundings, whole};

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
    tally: Tally,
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
            self.bytes += body as u64;
            // The blocks are there twice, and are written down once more on their way to the database.
            self.memory += 3 * held(&part.blocks) + weigh(&part.blocks) / 2 + body;
        }
    }
}

impl<R> Session<R> {
    /// How large a file is.
    pub(super) fn size(&self, file: &WantedFile) -> u64 {
        match &file.content {
            FileContent::Embedded(bytes) => bytes.len() as u64,
            FileContent::Entry(entry) => self.export.archive().size_of(entry).unwrap_or_default(),
        }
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
        Err(NoPages::Unfit) => {
            let original = original(session, ordinal, unlinked, bounds)?;
            (original, PageOutcome::Failed)
        }
        Err(NoPages::NoRoom) => return Err(MakeError::NoRoom),
        Err(NoPages::Export(error)) => return Err(error.into()),
    };
    for part in &mut parts {
        if part.body.is_none() {
            part.body = Some(body(&part.blocks)?);
        }
    }
    let before = pending.warnings.iter().copied();
    // How many are left out depends on which were chosen.
    let before = before.filter(|told| told.warning != ImportWarning::TagsLeftOut);
    tally.remember(&before.collect::<Vec<_>>());
    let note = session
        .note(ordinal)
        .context("a note is not in the export any more")?;
    let page = session
        .places
        .page(ordinal)
        .context("a note has no place in the import")?;
    Ok(Drafted {
        ordinal,
        page,
        above: session.places.above(ordinal, wishes.root),
        tags: wishes.tags.of(note, &mut tally),
        parts,
        outcome,
        tally,
    })
}

/// The page of a note whose content cannot be on one: it has the original as a file.
fn original<R>(
    session: &Session<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    bounds: Bounds<'_>,
) -> anyhow::Result<Whole> {
    let note = session
        .note(ordinal)
        .context("a note is not in the export any more")?;
    if let Ok(original) = with_original(session, note, unlinked, bounds) {
        return Ok(original);
    }
    // There are so many of them that no page can have them.
    let mut original = with_original(session, note, &[], bounds)?;
    original
        .tally
        .add(ImportWarning::FilesLeftOut, unlinked.len());
    Ok(original)
}

fn with_original<R>(
    session: &Session<R>,
    note: &Note,
    unlinked: &[String],
    bounds: Bounds<'_>,
) -> Result<Whole, Unfit> {
    let around = around(session);
    let surroundings = surroundings(session, &around, bounds.room / 3);
    let mut draft = page(&Document::default(), chosen(note, unlinked), surroundings)?;
    let mut tally = std::mem::take(&mut draft.tally);
    tally.once(ImportWarning::PageTooLarge);
    let entry = note.data_file.as_ref();
    if let Some(entry) = entry.filter(|entry| session.export.archive().contains(entry)) {
        draft.begin_with(WantedFile {
            id: FileId::generate(),
            name: entry.file_name().to_owned(),
            content: FileContent::Entry(entry.clone()),
        });
    }
    let title = PageTitle::nearest(&note.title);
    Ok(Whole {
        parts: parts(
            draft,
            &title,
            &mut tally,
            (space(session, bounds), bounds.is_over),
        )?,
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
        part.body = Some(body(&part.blocks)?);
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
        links: links(body.content.blocks()).pages.into_iter().collect(),
        body: FirstBody::new(body.snapshot, &body.content)?,
        files,
    })
}

/// The first document of a page. It is read again, as whoever opens the page first will do: so a page that
/// could not be opened is found here, and what search gets is what the document says.
pub(super) fn body(blocks: &[Block]) -> anyhow::Result<NewBody> {
    let snapshot = seed(blocks)?;
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let document = OctoEngine::load(ClientId::random(), &stored, engine_config())
        .context("a new page cannot be opened")?;
    Ok(NewBody {
        content: PageContent::new(read(&document.tree()?)),
        snapshot,
    })
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
