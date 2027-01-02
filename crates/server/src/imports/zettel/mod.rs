//! What an import asks of an export of Zettel itself: see [`Source`](super::source::Source).
//!
//! What a page has comes back as it was, but for what cannot be carried to another workspace: **who may open it, who made
//! it, and whoever it names**. Nobody gets access by an import, no link is published by one, and nobody is told anything.
//! All ids are new. An id in the file only says which page, file or thread of the same file is meant: the reader gives it as a
//! [`Foreign`](zettel_import::Foreign), and `rewrite.rs` alone puts one of ours in its place, for
//! what is on a page, with `threads.rs` and `properties.rs` for what is beside that.

mod listing;
mod properties;
mod rewrite;
mod threads;

use std::collections::HashSet;
use std::io::{Read, Seek};

use time::OffsetDateTime;
use zettel_api::{
    BlockContent, ImageAlign, ImportWarning, ItemOrdinal, PageEdit, Timestamp, WarningCount,
};
use zettel_db::imports::{ImportedProperties, PageTimes, PastTime};
use zettel_doc::blocks::held;
use zettel_import::{EntryPath, ImportError, PageRoom, Pieces, Sheet, SheetId, ZettelExport};

pub(super) use self::listing::{items, report};
use self::rewrite::Rewrite;
use super::blocks::{Draft, Unfit, with_id};
use super::labels::Labelled;
use super::parts::Extras;
use super::session::index;
use super::source::{Beside, Content, Originals, Said};
use super::tally::Tally;
use super::whole::NoPages;

/// The id of a page or a space where it comes from. Another import finds the page by it.
pub(super) fn source_id(sheet: &Sheet) -> String {
    match sheet.id {
        SheetId::Page(page) => page.as_text(),
        SheetId::Space(space) => space.as_text(),
    }
}

/// The tags of a page, which the person who imports it can choose from as from any other labels.
pub(super) fn labelled<R>(export: &ZettelExport<R>, sheet: &Sheet) -> Labelled {
    let mut labelled = Labelled::default();
    for tag in export.tags_of(sheet) {
        labelled.add(tag.name.clone(), Some(tag.color));
    }
    labelled.leave_out(export.unknown_tags(sheet));
    labelled
}

pub(super) fn file_in<R>(export: &ZettelExport<R>, entry: &EntryPath) -> Option<String> {
    Some(export.file_at(entry)?.id.as_text())
}

fn sheet<R>(export: &ZettelExport<R>, ordinal: ItemOrdinal) -> Result<&Sheet, Unfit> {
    export.sheets().get(index(ordinal)).ok_or(Unfit::TooLarge)
}

/// What can be true of a time that the file says.
fn past(said: Timestamp) -> PastTime {
    PastTime::nearest(said, OffsetDateTime::now_utc())
}

fn extras(sheet: &Sheet) -> Extras {
    let names = sheet.other_names.iter().take(PageEdit::MAX_OTHER_NAMES);
    Extras {
        icon: sheet.icon.clone(),
        other_names: names.cloned().collect(),
        times: sheet
            .times
            .map(|(created, edited)| PageTimes::new(past(created), past(edited))),
        threads: Vec::new(),
        properties: ImportedProperties::default(),
    }
}

/// Puts these files of a page at its end, each as what it was.
fn append<R>(rewrite: &mut Rewrite<'_, R>, sheet: &Sheet, unlinked: &[String], draft: &mut Draft) {
    let unlinked: HashSet<&str> = unlinked.iter().map(String::as_str).collect();
    if unlinked.is_empty() {
        return;
    }
    let files = rewrite.export().files_of(sheet).iter();
    for file in files.filter(|file| unlinked.contains(&*file.id.as_text())) {
        let file_id = rewrite.file(file.id, (ImportWarning::AttachmentWithoutContent, ""));
        let name = file.name.as_str().to_owned();
        let content = match file.is_image {
            true => BlockContent::Image {
                file_id,
                alt: name,
                width: None,
                align: ImageAlign::Start,
            },
            false => BlockContent::File { file_id, name },
        };
        draft.blocks.push(with_id(content, 0));
    }
}

pub(super) fn content<R: Read + Seek>(
    export: &mut ZettelExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Content, NoPages> {
    if sheet(export, ordinal)?.record.is_none() {
        // A space.
        return Ok(Content {
            extras: extras(sheet(export, ordinal)?),
            ..Content::default()
        });
    }
    let room = PageRoom {
        kept: beside.room / 3,
        all: beside.room,
        is_last: beside.is_all,
    };
    let mut pieces = match export.page(index(ordinal), room) {
        Ok(Some(pieces)) => pieces,
        Ok(None) => return damaged(export, ordinal, unlinked, beside),
        Err(ImportError::NoRoom { .. }) => return Err(NoPages::NoRoom),
        Err(error) => return Err(error.into()),
    };
    let sheet = sheet(export, ordinal)?;
    let mut extras = extras(sheet);
    let mut rewrite = Rewrite::new(export, beside);
    extras.properties = rewrite.properties(beside.places.page(ordinal), &mut pieces);
    let Pieces {
        blocks,
        threads,
        comments_left_out,
        is_damaged,
        ..
    } = pieces;
    extras.threads = rewrite.threads(threads);
    rewrite.leave_out(comments_left_out);
    if is_damaged {
        rewrite.tally.once(ImportWarning::DamagedContent);
    }
    let is_lost = blocks.is_none();
    let mut draft = Draft::default();
    match blocks {
        Some(blocks) => draft.blocks = rewrite.blocks(blocks),
        None => rewrite.tally.once(ImportWarning::DamagedContent),
    }
    append(&mut rewrite, sheet, unlinked, &mut draft);
    draft.memory = held(&draft.blocks);
    draft.was_a_page = true;
    (draft.files, draft.tally) = rewrite.end();
    if draft.memory > beside.room / 3 {
        return Err(NoPages::NoRoom);
    }
    Ok(Content {
        draft,
        extras,
        tally: Tally::default(),
        is_lost,
    })
}

/// A page whose file cannot be read. It has that, and what people have read of it, as files.
fn damaged<R: Read + Seek>(
    export: &mut ZettelExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Content, NoPages> {
    let (mut draft, extras) = without_content(export, ordinal, unlinked, (Said::Kept, beside))?;
    // One damaged page is one, also if what was said about it is damaged.
    draft.tally.remember(&[WarningCount {
        warning: ImportWarning::DamagedContent,
        count: 1,
    }]);
    let entries = originals(sheet(export, ordinal)?).into_iter().flatten();
    Originals::among(export.archive(), entries, beside.max_file_bytes).begin(&mut draft);
    Ok(Content {
        draft,
        extras,
        tally: Tally::default(),
        is_lost: true,
    })
}

/// The files with all of a page: the one for Zettel, and the one that people read.
pub(super) fn originals(sheet: &Sheet) -> [Option<&EntryPath>; 2] {
    [sheet.record.as_ref(), sheet.text.as_ref()]
}

/// What the list says of a page, with these files of it, its properties, and what was `said` about it. None of the words are there
/// that a thread was about.
pub(super) fn without_content<R: Read + Seek>(
    export: &mut ZettelExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    (said, beside): (Said, Beside<'_>),
) -> Result<(Draft, Extras), NoPages> {
    let room = match said {
        Said::Kept => beside.room / 3,
        // They are read all the same, and none is kept.
        Said::Counted => 0,
    };
    let said = export.beside_content(index(ordinal), room)?;
    let sheet = sheet(export, ordinal)?;
    let mut extras = extras(sheet);
    let mut rewrite = Rewrite::new(export, beside);
    if let Some(mut said) = said {
        extras.properties = rewrite.properties(beside.places.page(ordinal), &mut said);
        extras.threads = rewrite.threads(said.threads);
        rewrite.leave_out(said.comments_left_out);
        if said.is_damaged {
            rewrite.tally.once(ImportWarning::DamagedContent);
        }
    }
    let mut draft = Draft::default();
    append(&mut rewrite, sheet, unlinked, &mut draft);
    draft.memory = held(&draft.blocks);
    (draft.files, draft.tally) = rewrite.end();
    Ok((draft, extras))
}

#[cfg(test)]
mod tests;
