//! What an import asks of an export of Notion: see [`Source`](super::source::Source).
//!
//! Where everything is says the [`NotionExport`], and it has read the HTML already: from there on a page goes the way of a note of
//! Trilium. Markdown goes the way of a folder of notes ([`foreign`]). What a row has in its database is the same in
//! both forms, in `properties.rs`.

mod around;
mod listing;
mod properties;

use std::collections::HashSet;
use std::io::{Read, Seek};

use zettel_api::{Block, BlockContent, Icon, ImportWarning, Inline, ItemOrdinal, Mark};
use zettel_db::imports::{PageTimes, PastTime};
use zettel_doc::blocks::held;
use zettel_doc::markdown::Dialect;
use zettel_doc::words::without_title;
use zettel_import::{Attachment, Document, NotionExport, NotionSheet, NotionText};

use self::around::Around;
pub(super) use self::listing::{count, items, note, report};
use super::blocks::{Draft, FileContent, Files, Surroundings, Unfit, page, with_id};
use super::foreign;
use super::parts::Extras;
use super::session::index;
use super::source::{Beside, Content};
use super::tally::Tally;
use super::trilium::Around as Neighbourhood;
use super::whole::NoPages;

/// These files of a page, which its text does not show.
fn chosen<'n, R>(
    export: &'n NotionExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
) -> Vec<&'n Attachment> {
    let ids: HashSet<&str> = unlinked.iter().map(String::as_str).collect();
    let all = note(export, index(ordinal))
        .into_iter()
        .flat_map(|note| &note.attachments);
    all.filter(|file| ids.contains(file.id.as_str())).collect()
}

/// The blocks that the parser has made, with the files that go at the end.
fn draft<R>(
    export: &NotionExport<R>,
    document: &Document,
    (ordinal, unlinked): (ItemOrdinal, &[String]),
    beside: Beside<'_>,
) -> Result<Draft, Unfit> {
    let around = Neighbourhood {
        tree: export.tree(),
        places: beside.places,
    };
    let surroundings = Surroundings {
        notes: &around,
        max_file_bytes: beside.max_file_bytes,
        room: beside.room / 3,
    };
    page(document, chosen(export, ordinal, unlinked), surroundings)
}

fn extras(sheet: Option<&NotionSheet>) -> Extras {
    let now = time::OffsetDateTime::now_utc();
    let past = |time: time::OffsetDateTime| PastTime::nearest(time.into(), now);
    let times = sheet.and_then(|sheet| sheet.times);
    let icon = sheet.and_then(|sheet| sheet.icon.clone());
    Extras {
        icon: icon.and_then(|icon| Icon::try_from(icon).ok()),
        times: times.map(|(made, edited)| PageTimes::new(past(made), past(edited))),
        ..Extras::default()
    }
}

pub(super) fn content<R: Read + Seek>(
    export: &mut NotionExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Content, NoPages> {
    let place = index(ordinal);
    let text = export.text(place, beside.room).map_err(NoPages::of)?;
    let mut tally = Tally::default();
    let (mut draft, is_lost) = match text {
        NotionText::Html(converted) => {
            tally = Tally::of(&converted);
            (
                draft(export, &converted.document, (ordinal, unlinked), beside)?,
                false,
            )
        }
        NotionText::Nothing => (
            draft(export, &Document::default(), (ordinal, unlinked), beside)?,
            false,
        ),
        NotionText::Damaged => {
            tally.once(ImportWarning::DamagedContent);
            (
                draft(export, &Document::default(), (ordinal, unlinked), beside)?,
                true,
            )
        }
        NotionText::TooLong => return Err(NoPages::Unfit),
        NotionText::Markdown { text, is_damaged } => {
            if is_damaged {
                tally.once(ImportWarning::InvalidUtf8);
            }
            let mut around = Around::new(export, place, beside);
            let blocks = foreign::blocks(&text, Dialect::Notion, &mut around, beside.room)?;
            let title = note(export, place).map(|note| zettel_api::PageTitle::nearest(&note.title));
            let mut blocks = match title {
                // A page can say its title once more, and the heading at its top is gone already.
                Some(title) if title.as_str().is_empty() => blocks,
                Some(title) => without_title(blocks, &title),
                None => blocks,
            };
            for file in chosen(export, ordinal, unlinked) {
                blocks.extend(around.at_the_end(file));
            }
            if held(&blocks) > beside.room / 3 {
                return Err(NoPages::NoRoom);
            }
            (around.draft(blocks), false)
        }
    };
    let mut extras = extras(export.sheet(place));
    let (properties, rest) = properties::of(export, ordinal, beside, &mut tally);
    extras.properties = properties;
    begin_with(&mut draft, rest, beside.max_file_bytes);
    Ok(Content {
        draft,
        extras,
        tally,
        is_lost,
    })
}

/// How much text of cells is at the top of a page, in bytes, and what a line break counts there: a page can have only so many. The
/// page of a row has to fit whatever somebody has written into a cell, because nothing else is left to try then.
const MOST_OF_CELLS: usize = 200_000;
const LINE_BREAK: usize = 20;

/// Puts what no cell can hold at the top of a page: as a paragraph, or as a file if it is more than somebody reads there.
fn begin_with(draft: &mut Draft, rest: Vec<(String, String)>, most_bytes: u64) {
    let (mut room, mut blocks) = (MOST_OF_CELLS, Vec::new());
    for (name, text) in rest {
        let weight = name.len() + text.len() + LINE_BREAK * text.matches('\n').count();
        if let Some(left) = room.checked_sub(weight) {
            room = left;
            blocks.push(line((name, text)));
            continue;
        }
        let mut files = Files::new(most_bytes);
        let name = format!("{name}.txt");
        let file_id = files.add(
            FileContent::Embedded(text.into_bytes()),
            &name,
            &mut draft.tally,
        );
        draft.files.append(&mut files.wanted);
        blocks.push(with_id(BlockContent::File { file_id, name }, 0));
    }
    draft.blocks.splice(0..0, blocks);
    draft.memory = held(&draft.blocks);
}

/// What no cell can hold, as a paragraph that begins with the name of its column.
fn line((name, text): (String, String)) -> Block {
    let words = |text: String, marks| Inline::Text { text, marks };
    let mut line = vec![words(format!("{name}:"), vec![Mark::Bold])];
    for (at, text) in text.lines().enumerate() {
        match at {
            0 => line.push(words(format!(" {text}"), Vec::new())),
            _ => {
                line.push(Inline::LineBreak);
                line.push(words(text.to_owned(), Vec::new()));
            }
        }
    }
    line.retain(|inline| !matches!(inline, Inline::Text { text, .. } if text.is_empty()));
    with_id(BlockContent::Paragraph { text: line }, 0)
}

/// What the list says of a page, with these files of it and with what it has in its database.
pub(super) fn without_content<R>(
    export: &NotionExport<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<(Draft, Extras), NoPages> {
    let mut draft = draft(export, &Document::default(), (ordinal, unlinked), beside)?;
    let mut extras = extras(export.sheet(index(ordinal)));
    let (properties, rest) = properties::of(export, ordinal, beside, &mut draft.tally);
    extras.properties = properties;
    begin_with(&mut draft, rest, beside.max_file_bytes);
    Ok((draft, extras))
}

#[cfg(test)]
mod tests;
