//! Finding out what is in the notes of an export, before anything is made. It says so for each of them.

use std::io::{Read, Seek};

use zettel_api::ImportWarning;
use zettel_db::imports::{ReadNote, UnreadNote};

use super::blocks::{FileContent, WantedFile};
use super::session::Session;
use super::source::Said;
use super::tally::Tally;
use super::whole::{Bounds, NoPages, Whole, whole};

/// How many notes are read at once, and how many bytes of text. After that the next import has its turn. The work on a
/// note is in proportion to its length, so this is what limits a turn: one that is longer goes alone.
pub(super) const MOST_NOTES: u16 = 200;
pub(super) const MOST_BYTES: u64 = 1 << 20;

/// How many bytes of files can be compared in the time that a byte of text takes.
const FILES_FOR_TEXT: u64 = 64;

/// Reads the first of these notes: as many as go into one turn, and at least one if there are any. It ends early if
/// nobody asks for them any more.
pub(super) fn read_some<R: Read + Seek>(
    session: &mut Session<R>,
    next: &[UnreadNote],
    bounds: Bounds<'_>,
) -> Result<Vec<ReadNote>, NoPages> {
    let mut found = Vec::new();
    let mut bytes = 0;
    for unread in next {
        let length = session.export.text_bytes(unread.ordinal);
        if !found.is_empty() && bytes + length > MOST_BYTES {
            break;
        }
        bytes += length;
        match read(session, unread, bounds) {
            Ok((note, more)) => {
                found.push(note);
                bytes += more / FILES_FOR_TEXT;
            }
            // It has all the memory for itself the next time.
            Err(NoPages::NoRoom) if !found.is_empty() => break,
            Err(error) => return Err(error),
        }
        if (bounds.is_over)() {
            break;
        }
    }
    Ok(found)
}

/// What is in a note, and how many bytes of files had to be read for it.
fn read<R: Read + Seek>(
    session: &mut Session<R>,
    unread: &UnreadNote,
    bounds: Bounds<'_>,
) -> Result<(ReadNote, u64), NoPages> {
    let ordinal = unread.ordinal;
    // What the list says of it, and then what is in it.
    let mut tally = Tally::from_counts(&unread.warnings);
    let whole = match whole(session, ordinal, &[], bounds) {
        Ok(whole) => whole,
        Err(NoPages::Unfit) => {
            tally.once(ImportWarning::PageTooLarge);
            // Whoever reads the report knows as well what becomes of what was said about it.
            let (export, beside) = session.split((bounds.room, session.is_all));
            let (draft, extras) = export.without_content(ordinal, &[], (Said::Kept, beside))?;
            tally.add_all(&draft.tally);
            let originals = session.export.originals(ordinal, session.max_file_bytes);
            tally.add(ImportWarning::FilesLeftOut, originals.too_large.len());
            let sizes = originals.kept.into_iter();
            let sizes = sizes.filter_map(|file| session.export.archive().size_of(file));
            let note = ReadNote {
                ordinal,
                is_hopeless: true,
                files: sizes.collect(),
                shows: Vec::new(),
                copies: Vec::new(),
                warnings: tally.counts(),
                details: tally.details(),
                needs: extras.properties.needs(),
            };
            return Ok((note, 0));
        }
        Err(error) => return Err(error),
    };
    let Whole {
        parts,
        is_lost,
        tally: more,
    } = whole;
    tally.add_all(&more);
    let needs = parts.first().map(|part| part.extras.properties.needs());
    let files: Vec<WantedFile> = parts.into_iter().flat_map(|part| part.files).collect();
    let (copies, compared) = session.export.copies(ordinal, &files)?;
    let shows = files.iter().filter_map(|file| match &file.content {
        FileContent::Entry(entry) => session.export.attachment_in(entry),
        FileContent::Embedded(_) => None,
    });
    let note = ReadNote {
        ordinal,
        is_hopeless: is_lost,
        shows: shows.collect(),
        copies,
        files: files.iter().map(|file| session.size(file)).collect(),
        warnings: tally.counts(),
        details: tally.details(),
        needs: needs.unwrap_or_default(),
    };
    Ok((note, compared))
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
