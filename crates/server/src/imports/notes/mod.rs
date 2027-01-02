//! What an import asks of a folder of Markdown, also one that is a vault of Obsidian: see
//! [`Source`](super::source::Source).
//!
//! Where everything is says the [`Vault`], and what a text says [`read_foreign`]. Here the two come together: what a link leads
//! to gets the page or the file that it has in this workspace.

mod around;
mod listing;
mod properties;

use std::collections::HashSet;
use std::io::{Read, Seek};

use time::OffsetDateTime;
use zettel_api::{
    Block, BlockContent, FileId, HeadingLevel, ImageAlign, ImportWarning, Inline, ItemOrdinal,
    MarkdownLoss, TagName,
};
use zettel_db::imports::{ImportedProperties, PageTimes, PastTime};
use zettel_doc::blocks::held;
use zettel_doc::markdown::{
    Address, Changed, Changes, Dialect, Foreign, Leads, Losses, ParseError, Surroundings as _,
    read_foreign, weigh_foreign,
};
use zettel_doc::words::without_title;
use zettel_import::{Card, EntryPath, Front, ImportError, Kind, Leaf, Vault, VaultFile, Written};

use self::around::Around;
pub(super) use self::listing::{count, items, leaf, report};
use super::blocks::{Draft, Unfit, with_id};
use super::labels::Labelled;
use super::parts::Extras;
use super::session::index;
use super::source::{Beside, Content};
use super::tally::Tally;
use super::whole::NoPages;

/// The most blocks of one note, which can go on several pages.
const MOST_BLOCKS: usize = 200_000;

/// The tags of a note, which the person who imports it can choose from as from any other labels.
pub(super) fn labelled(leaf: &Leaf) -> Labelled {
    let mut labelled = Labelled::default();
    for tag in &leaf.tags {
        match TagName::try_from(tag.clone()) {
            Ok(tag) => labelled.add(tag, None),
            Err(_no_name) => labelled.leave_out(1),
        }
    }
    labelled
}

fn numbered<R>(vault: &Vault<R>, ordinal: ItemOrdinal) -> Result<&Leaf, Unfit> {
    listing::leaf(vault, index(ordinal)).ok_or(Unfit::TooLarge)
}

fn extras(leaf: &Leaf) -> Extras {
    let past = |time| PastTime::nearest(time, OffsetDateTime::now_utc());
    let times = leaf.times;
    Extras {
        icon: None,
        other_names: leaf.other_names.clone(),
        times: times.map(|(made, edited)| PageTimes::new(past(made), past(edited))),
        threads: Vec::new(),
        properties: ImportedProperties::default(),
    }
}

pub(super) fn content<R: Read + Seek>(
    vault: &mut Vault<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<Content, NoPages> {
    let written = match vault.written(index(ordinal), beside.room) {
        Ok(written) => written,
        Err(ImportError::NoRoom { .. }) => return Err(NoPages::NoRoom),
        Err(error) => return Err(error.into()),
    };
    let leaf = numbered(vault, ordinal)?;
    let mut around = Around::new(vault, ordinal, beside);
    let mut blocks = match written {
        Some(Written::Note {
            front,
            text,
            is_damaged,
        }) => {
            if is_damaged {
                around.tally.once(ImportWarning::InvalidUtf8);
            }
            let mut blocks = note(&front, &text, leaf, (&mut around, beside.room))?;
            // The drawing itself is in what no page of Obsidian shows.
            if front.is_of_drawing() {
                around.tally.once(ImportWarning::DrawingAsText);
                blocks.extend(original(leaf, &mut around));
            }
            blocks
        }
        Some(Written::Canvas(cards)) => {
            let mut blocks = canvas(cards, (&mut around, beside.room))?;
            blocks.extend(original(leaf, &mut around));
            blocks
        }
        None => match &leaf.note {
            // A folder.
            None => Vec::new(),
            Some(_) if leaf.kind == Kind::Canvas => {
                original(leaf, &mut around).into_iter().collect()
            }
            Some(note) if vault.archive().size_of(note) > Some(vault.most_of_note()) => {
                return Err(NoPages::Unfit);
            }
            Some(_) => return Ok(damaged(leaf, unlinked, around)),
        },
    };
    append(leaf, unlinked, &mut around, &mut blocks);
    let memory = held(&blocks);
    if memory > beside.room / 3 {
        return Err(NoPages::NoRoom);
    }
    Ok(Content {
        draft: around.draft(blocks),
        extras: extras(leaf),
        tally: Tally::default(),
        is_lost: false,
    })
}

/// The blocks of a text.
fn text<R>(
    markdown: &str,
    (around, room): (&mut Around<'_, R>, usize),
) -> Result<Vec<Block>, NoPages> {
    if weigh_foreign(markdown) > room {
        return Err(NoPages::NoRoom);
    }
    let dialect = around.dialect();
    let read = read_foreign(markdown, dialect, around, MOST_BLOCKS);
    let read = read.map_err(|error| match error {
        ParseError::TooManyBlocks { .. } | ParseError::TooLong { .. } => NoPages::Unfit,
    })?;
    let Foreign {
        blocks,
        lost,
        changed,
    } = read;
    tell(&changed, &mut around.tally);
    count_losses(&lost, &mut around.tally);
    let blocks = blocks.into_iter().map(|block| Block {
        id: with_id(BlockContent::Divider, 0).id,
        ..block
    });
    Ok(blocks.collect())
}

fn note<R>(
    front: &Front,
    markdown: &str,
    leaf: &Leaf,
    (around, room): (&mut Around<'_, R>, usize),
) -> Result<Vec<Block>, NoPages> {
    let mut blocks: Vec<Block> = properties::shown(front, around).into_iter().collect();
    // A heading that says the title once more would be there twice.
    blocks.extend(without_title(text(markdown, (around, room))?, &leaf.title));
    Ok(blocks)
}

/// What is written on a canvas, and the canvas itself as a file: no page can draw it.
fn canvas<R>(
    cards: Vec<Card>,
    (around, room): (&mut Around<'_, R>, usize),
) -> Result<Vec<Block>, NoPages> {
    around.tally.once(ImportWarning::DrawingAsText);
    let mut blocks = Vec::new();
    let mut left = room;
    for card in cards {
        match card {
            Card::Text(markdown) => {
                left = left.saturating_sub(4 * markdown.len());
                blocks.extend(text(&markdown, (around, left))?);
            }
            Card::Group(name) => {
                let text = line(&name, around);
                let level = HeadingLevel::Three;
                blocks.push(with_id(BlockContent::Heading { level, text }, 0));
            }
            Card::Link(address) => {
                let text = line(&address, around);
                blocks.push(with_id(BlockContent::Paragraph { text }, 0));
            }
            Card::File(path) => {
                let content = match around.leads(Address::Name(&path)) {
                    Leads::Page { page, .. } => BlockContent::PageLink { page_id: page },
                    Leads::File { file, name } => BlockContent::File {
                        file_id: Some(file),
                        name,
                    },
                    Leads::Picture { file, name } => BlockContent::Image {
                        file_id: Some(file),
                        alt: name,
                        width: None,
                        align: ImageAlign::Start,
                    },
                    Leads::Nowhere => BlockContent::Paragraph {
                        text: line(&path, around),
                    },
                };
                blocks.push(with_id(content, 0));
            }
        }
    }
    Ok(blocks)
}

/// What is different from what the text says, and what that is about.
fn tell(changed: &Changes, tally: &mut Tally) {
    for (what, times) in changed.counts() {
        let told = changed.told().iter().filter(|told| told.what == what);
        let about = told.fold(0, |about, told| {
            tally.tell(changed_as(what), &told.text, told.times);
            about + told.times
        });
        tally.add(changed_as(what), times.saturating_sub(about));
    }
}

/// One line of text, whose links are links.
fn line<R>(text: &str, around: &mut Around<'_, R>) -> Vec<Inline> {
    let dialect = around.dialect();
    let (line, changed) = zettel_doc::markdown::read_foreign_line(text, dialect, around);
    tell(&changed, &mut around.tally);
    line
}

/// The file of a note, on its page.
fn original<R>(leaf: &Leaf, around: &mut Around<'_, R>) -> Option<Block> {
    let entry = leaf.note.as_ref()?;
    let file = around.file(entry);
    Some(shown(file, entry, false))
}

/// A file on a line of its own. One that stays out leaves its name there.
fn shown(file_id: Option<FileId>, entry: &EntryPath, is_picture: bool) -> Block {
    let name = entry.file_name().to_owned();
    let content = match (file_id, is_picture) {
        (None, _) => BlockContent::Paragraph {
            text: vec![Inline::Text {
                text: name,
                marks: Vec::new(),
            }],
        },
        (Some(_), true) => BlockContent::Image {
            file_id,
            alt: name,
            width: None,
            align: ImageAlign::Start,
        },
        (Some(_), false) => BlockContent::File { file_id, name },
    };
    with_id(content, 0)
}

/// Puts these files of a page at its end.
fn append<R>(
    leaf: &Leaf,
    unlinked: &[String],
    around: &mut Around<'_, R>,
    blocks: &mut Vec<Block>,
) {
    let unlinked: HashSet<&str> = unlinked.iter().map(String::as_str).collect();
    let (own, all) = (leaf.files.iter(), around.vault.files());
    // On the page of the loose files there are also new ones of a folder whose page is there and stays as it is.
    let files: Vec<&VaultFile> = match leaf.kind {
        Kind::Files => all.iter().collect(),
        Kind::Note | Kind::Canvas | Kind::Folder => own.filter_map(|at| all.get(*at)).collect(),
    };
    for file in files
        .into_iter()
        .filter(|file| unlinked.contains(&*file.id))
    {
        let file_id = around.file(&file.entry);
        blocks.push(shown(file_id, &file.entry, file.is_picture()));
    }
}

/// A note whose file cannot be read. Its page has that file, if it is there.
fn damaged<R>(leaf: &Leaf, unlinked: &[String], mut around: Around<'_, R>) -> Content {
    around.tally.once(ImportWarning::DamagedContent);
    let mut blocks: Vec<Block> = original(leaf, &mut around).into_iter().collect();
    append(leaf, unlinked, &mut around, &mut blocks);
    Content {
        draft: around.draft(blocks),
        extras: extras(leaf),
        tally: Tally::default(),
        is_lost: true,
    }
}

/// What the list says of a note, with these files of it.
pub(super) fn without_content<R>(
    vault: &Vault<R>,
    ordinal: ItemOrdinal,
    unlinked: &[String],
    beside: Beside<'_>,
) -> Result<(Draft, Extras), NoPages> {
    let leaf = numbered(vault, ordinal)?;
    let mut around = Around::new(vault, ordinal, beside);
    let mut blocks = Vec::new();
    append(leaf, unlinked, &mut around, &mut blocks);
    Ok((around.draft(blocks), extras(leaf)))
}

fn changed_as(what: Changed) -> ImportWarning {
    match what {
        Changed::Anchor => ImportWarning::AnchorLost,
        Changed::AddressAsText => ImportWarning::AddressAsText,
        Changed::EmbedAsLink => ImportWarning::IncludedNoteAsLink,
        Changed::RemotePictureAsLink => ImportWarning::RemoteImageAsLink,
        Changed::PictureAsLink => ImportWarning::PictureAsLink,
        Changed::PictureMoved => ImportWarning::PictureMoved,
        Changed::CommentRemoved => ImportWarning::CommentRemoved,
        Changed::PictureVersion => ImportWarning::PictureVersionLeftOut,
        Changed::CommentUnclear => ImportWarning::CommentUnclear,
        Changed::TaskState => ImportWarning::CustomTaskState,
        Changed::UnknownCallout => ImportWarning::UnknownCallout,
        Changed::FoldedCallout => ImportWarning::CalloutAsToggle,
        Changed::FootnoteAsText => ImportWarning::FootnoteAsText,
        Changed::FormulaAsText => ImportWarning::FormulaAsText,
        Changed::HtmlAsText => ImportWarning::HtmlAsText,
    }
}

fn count_losses(lost: &Losses, tally: &mut Tally) {
    for loss in lost {
        tally.once(match loss {
            MarkdownLoss::HeadingLevel => ImportWarning::HeadingLevelLost,
            MarkdownLoss::TableAlignment | MarkdownLoss::TableLayout => ImportWarning::LayoutLost,
            MarkdownLoss::Nesting => ImportWarning::NestingFlattened,
            MarkdownLoss::Address | MarkdownLoss::LinkDefinition => ImportWarning::LinkRemoved,
            MarkdownLoss::Image => ImportWarning::PictureAsLink,
            MarkdownLoss::Color
            | MarkdownLoss::Comment
            | MarkdownLoss::ImageWidth
            | MarkdownLoss::ImageAlign
            | MarkdownLoss::HtmlHeight
            | MarkdownLoss::LongLines
            | MarkdownLoss::ListNumber
            | MarkdownLoss::UnknownBlock
            | MarkdownLoss::LinkTitle
            | MarkdownLoss::CodeInfo => ImportWarning::FormattingLost,
        });
    }
}

/// Which program a folder is of, in the words of the API.
fn source_of(dialect: Dialect) -> zettel_api::ImportSource {
    match dialect {
        Dialect::Markdown => zettel_api::ImportSource::Markdown,
        Dialect::Obsidian => zettel_api::ImportSource::Obsidian,
    }
}

#[cfg(test)]
mod tests;
