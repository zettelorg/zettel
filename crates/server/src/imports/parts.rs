//! A note that is too much for one page goes on in pages below its own.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use zettel_api::{
    Block, BlockContent, FileId, Icon, ImportWarning, Indent, OtherName, PageId, PageTitle,
    WIRE_LIMITS,
};
use zettel_db::body::NewBody;
use zettel_db::imports::{ImportedProperties, ImportedThread, PageTimes};
use zettel_doc::blocks::{ListNumbers, links, weigh};

use super::blocks::{Draft, Unfit, WantedFile, Weight, change_files, line_to};
use super::marks::share_threads;
use super::tally::Tally;
use crate::content::first_document_with_threads;

/// How often smaller parts are tried when one does not fit in a document.
const TRIES: u32 = 4;

/// How much memory it takes to make a page, for what it takes when it is open, and a bit.
const ROOM_TO_WEIGHT: usize = 6;

/// One of the pages of a note.
#[derive(Debug)]
pub(super) struct Part {
    /// `None` for the first, which is the page of the note itself.
    pub(super) id: Option<PageId>,
    pub(super) title: PageTitle,
    pub(super) blocks: Vec<Block>,
    pub(super) files: Vec<WantedFile>,
    /// If it was made already, to find out whether it can be.
    pub(super) body: Option<NewBody>,
    pub(super) extras: Extras,
}

/// What a page has beside its text and its files.
#[derive(Debug, Default)]
pub(super) struct Extras {
    pub(super) icon: Option<Icon>,
    pub(super) other_names: Vec<OtherName>,
    /// Those of the note, for each of its pages. `None` if the program does not say them.
    pub(super) times: Option<PageTimes>,
    /// Oldest first.
    pub(super) threads: Vec<ImportedThread>,
    pub(super) properties: ImportedProperties,
}

impl Extras {
    /// All of it belongs to the first page, but for the threads about words, which go where these are.
    pub(super) fn put_on(self, parts: &mut [Part]) {
        let threads = self.threads;
        for part in &mut *parts {
            part.extras.times = self.times;
        }
        if let Some(first) = parts.first_mut() {
            first.extras = Self {
                threads: Vec::new(),
                ..self
            };
        }
        share_threads(parts, threads);
    }
}

/// What there is for the pages of a note.
#[derive(Debug, Clone, Copy)]
pub(super) struct Space {
    /// The memory for making them.
    pub(super) room: usize,
    /// Whether there is no more on this server. Then the pages are as small as they have to be.
    pub(super) is_all: bool,
    /// The memory that one of them may take when somebody opens it.
    pub(super) most_of_page: usize,
}

/// The pages of a note, in their order. Each but the last says where it goes on. `tally` hears of it if there
/// are several.
///
/// Each part ends before a block of the first level. Only if there is none for longer than a page, it ends
/// between others, and what follows moves up as far as it has to.
pub(super) fn parts(
    draft: Draft,
    title: &PageTitle,
    tally: &mut Tally,
    (space, is_over): (Space, &dyn Fn() -> bool),
) -> Result<Vec<Part>, Unfit> {
    let Draft {
        blocks,
        files,
        memory,
        was_a_page,
        ..
    } = draft;
    // The parts are copies.
    let room = space.room.checked_sub(2 * memory).ok_or(Unfit::NoRoom)?;
    let most_of_page = match space.is_all {
        true => space.most_of_page.min(room / ROOM_TO_WEIGHT),
        false => space.most_of_page,
    };
    let is_too_heavy = |block: &Block| weigh(std::slice::from_ref(block)) > most_of_page;
    if blocks.iter().any(is_too_heavy) {
        return Err(Unfit::TooLarge);
    }
    let fits_on_one = weigh(&blocks) <= most_of_page
        && blocks.len() <= WIRE_LIMITS.page_blocks
        && files.len() <= Weight::PAGE.files;
    if was_a_page && fits_on_one {
        let mut found = Tally::default();
        let mut parts = named(vec![blocks.clone()], title);
        share_files(&mut parts, &files, &mut found);
        match can_be_made(&mut parts, room, is_over) {
            Ok(true) => {
                tally.add_all(&found);
                return Ok(parts);
            }
            Err(error) if !space.is_all => return Err(error),
            Ok(false) | Err(_) => {}
        }
    }
    let page = Weight::page_within(most_of_page);
    for try_number in 0..TRIES {
        let most = page.divided(1 << try_number);
        let mut found = Tally::default();
        let cut = cut(&blocks, &most)?;
        let mut parts = named(cut, title);
        share_files(&mut parts, &files, &mut found);
        if can_be_made(&mut parts, room, is_over)? {
            found.add(
                ImportWarning::ContinuedOnSubpages,
                parts.len().saturating_sub(1),
            );
            tally.add_all(&found);
            return Ok(parts);
        }
    }
    Err(Unfit::TooLarge)
}

/// Makes the documents of those parts that may be too large for one.
fn can_be_made(parts: &mut [Part], room: usize, is_over: &dyn Fn() -> bool) -> Result<bool, Unfit> {
    for part in parts {
        if is_over() {
            // Nobody asks for the result any more.
            return Err(Unfit::TooLarge);
        }
        let weight = Weight::of(&part.blocks);
        if weight.takes_to_make() > room {
            return Err(Unfit::NoRoom);
        }
        if weight.is_large() {
            let Ok(body) = first_document_with_threads(&part.blocks) else {
                return Ok(false);
            };
            part.body = Some(body);
        }
    }
    Ok(true)
}

/// The blocks of each page.
fn cut(blocks: &[Block], most: &Weight) -> Result<Vec<Vec<Block>>, Unfit> {
    let mut parts = Vec::new();
    let mut numbers = ListNumbers::default();
    let mut rest = blocks;
    loop {
        // The last page needs no line that says where it goes on.
        let is_last = fitting(rest, &most.with_the_line())? == rest.len();
        let end = if is_last {
            rest.len()
        } else {
            place_to_end(rest, fitting(rest, most)?)
        };
        let (part, later) = rest.split_at(end);
        parts.push(on_its_own(part, &mut numbers));
        if later.is_empty() {
            return Ok(parts);
        }
        rest = later;
    }
}

/// How many of the first blocks go on one page: at least one. Fails if that alone is too much.
fn fitting(blocks: &[Block], most: &Weight) -> Result<usize, Unfit> {
    let mut weight = Weight::default();
    let mut files = HashSet::new();
    for (index, block) in blocks.iter().enumerate() {
        let one = Weight::of(std::slice::from_ref(block));
        if !one.fits_alone() {
            return Err(Unfit::TooLarge);
        }
        files.extend(links(std::slice::from_ref(block)).files);
        weight.add(&one);
        weight.files = files.len();
        if index > 0 && !weight.is_within(most) {
            return Ok(index);
        }
    }
    Ok(blocks.len())
}

/// Before the last block that is as far left as any, of those up to `fits`.
fn place_to_end(blocks: &[Block], fits: usize) -> usize {
    let places = blocks.iter().enumerate().take(fits + 1).skip(1);
    let best = places.min_by_key(|(index, block)| (block.indent, Reverse(*index)));
    best.map_or(fits.max(1), |(index, _)| index)
}

/// These blocks as they are without those before them. `numbers` follows the lists through all parts.
fn on_its_own(part: &[Block], numbers: &mut ListNumbers) -> Vec<Block> {
    let mut left = Indent::MAX.get();
    let mut own = ListNumbers::default();
    let mut blocks = Vec::with_capacity(part.len() + 1);
    for block in part {
        let mut block = block.clone();
        let number = numbers.next(block.indent, &block.content);
        // What the block was in may be on the page before.
        left = left.min(block.indent.get());
        block.indent = Indent::try_from(block.indent.get() - left).unwrap_or(Indent::MIN);
        if let BlockContent::Numbered { start, .. } = &mut block.content
            && let Some(number) = number
            && own.item(block.indent, *start).number != number.number
        {
            *start = Some(number.number);
        }
        own.next(block.indent, &block.content);
        blocks.push(block);
    }
    blocks
}

fn named(cut: Vec<Vec<Block>>, title: &PageTitle) -> Vec<Part> {
    let count = cut.len();
    let numbered = cut.into_iter().enumerate();
    let mut parts: Vec<Part> = numbered
        .map(|(index, blocks)| Part {
            id: (index > 0).then(PageId::generate),
            title: match index {
                0 => title.clone(),
                index => title.with_suffix(&format!(" ({})", index + 1)),
            },
            blocks,
            files: Vec::new(),
            body: None,
            extras: Extras::default(),
        })
        .collect();
    let next: Vec<Option<PageId>> = parts.iter().skip(1).map(|part| part.id).collect();
    for (part, next) in parts.iter_mut().take(count - 1).zip(next) {
        part.blocks.extend(next.map(line_to));
    }
    parts
}

/// Gives each part the files that it names. A file belongs to one page, so another one gets a copy.
fn share_files(parts: &mut [Part], files: &[WantedFile], tally: &mut Tally) {
    let files: HashMap<FileId, &WantedFile> = files.iter().map(|file| (file.id, file)).collect();
    let mut given = HashSet::new();
    for part in parts {
        let mut changed = HashMap::new();
        for id in links(&part.blocks).files {
            let Some(file) = files.get(&id) else {
                continue;
            };
            if part.files.len() >= Weight::PAGE.files {
                // All of them are in one table.
                changed.insert(id, None);
                tally.once(ImportWarning::FilesLeftOut);
                continue;
            }
            let mut file = (*file).clone();
            if !given.insert(id) {
                file.id = FileId::generate();
                changed.insert(id, Some(file.id));
            }
            part.files.push(file);
        }
        change_files(&mut part.blocks, &changed);
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
