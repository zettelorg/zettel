//! Files of a page in its Markdown: the line that shows one, and the text of somebody who sends files along with it and
//! does not know yet how they will be called.
//!
//! Such a text names a file by its place among those that came with it, counted from 0: `![a map](file:0)`, or
//! `[the plan](file:1)`. No other text can have such an address, so nothing that is on a page already is meant by it.
//! What stands in code is no link, and stays.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use zettel_api::{
    Block, BlockContent, FileId, FileKind, ImageAlign, LinkHref, StoredFile, UploadedFile,
};

use super::parse::{ParseError, parse, parser};
use super::render::file_link;
use super::{Names, SEPARATOR};
use crate::blocks::links;

/// How the text names a file that comes with it.
const SENT_ALONG: &str = "file:";

/// Whether a text may name a file that comes with it. One that does not is one that nobody has to look at more closely.
#[must_use]
pub fn names_files(markdown: &str) -> bool {
    markdown.contains(SENT_ALONG)
}

/// The one line of Markdown that shows a file: a picture as itself, and any other as a link with its name. Everything
/// that tells how to show a file says this.
#[must_use]
pub fn file_line(file: &StoredFile) -> String {
    let link = file_link(file.name.as_str(), Some(LinkHref::file(file.id).as_str()));
    match shown_as(file.kind) {
        Shown::Picture => format!("!{link}"),
        Shown::Link => link,
    }
}

/// What is told about a file that was put on a page just now, with the line that shows it. Nothing else makes one.
#[must_use]
pub fn uploaded(file: StoredFile) -> UploadedFile {
    let markdown = file_line(&file);
    let StoredFile {
        id,
        name,
        kind,
        size_bytes,
    } = file;
    UploadedFile {
        id,
        name,
        kind,
        size_bytes,
        markdown,
    }
}

/// The block that [`file_line`] is.
#[must_use]
pub fn file_block(file: &StoredFile) -> Block {
    let (file_id, name) = (Some(file.id), file.name.as_str().to_owned());
    Block::new(match shown_as(file.kind) {
        Shown::Picture => BlockContent::Image {
            file_id,
            alt: name,
            width: None,
            align: ImageAlign::default(),
        },
        Shown::Link => BlockContent::File { file_id, name },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Picture,
    Link,
}

fn shown_as(kind: FileKind) -> Shown {
    match kind {
        FileKind::Image => Shown::Picture,
        FileKind::Audio | FileKind::Video | FileKind::Document => Shown::Link,
    }
}

/// A text names a file that did not come with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub struct NoSuchFile {
    pub number: usize,
    pub count: usize,
}

impl fmt::Display for NoSuchFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { number, count } = self;
        write!(f, "the text names `{SENT_ALONG}{number}`, and ")?;
        match count {
            0 => write!(f, "no file came with it"),
            1 => write!(f, "one file came with it, which is `{SENT_ALONG}0`"),
            _ => write!(
                f,
                "{count} files came with it: the first is `{SENT_ALONG}0`"
            ),
        }
    }
}

/// Where a text has the address of a file that came with it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    address: Range<usize>,
    number: usize,
}

/// Where a text has the `!` that makes a picture of a link to such a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PictureSign {
    at: usize,
    number: usize,
    /// Where the picture ends, if it is nothing but its name in brackets: `![map]`, with `[map]: file:0` elsewhere.
    bare_until: Option<usize>,
}

/// Markdown whose author has sent files along, and which names none that did not come. So whoever has one of these can
/// store the files: nothing about them is wrong in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WithFiles {
    markdown: String,
    found: Found,
}

impl WithFiles {
    /// Reads a text with which `count` files came.
    ///
    /// # Errors
    ///
    /// If it names another one.
    pub fn read(markdown: String, count: usize) -> Result<Self, NoSuchFile> {
        let found = find(&markdown);
        match found.places.iter().find(|place| place.number >= count) {
            Some(&Place { number, .. }) => Err(NoSuchFile { number, count }),
            None => Ok(Self { markdown, found }),
        }
    }

    /// The text as its author wrote it.
    #[must_use]
    pub fn as_sent(&self) -> &str {
        &self.markdown
    }

    /// The text as a page can have it, now that the files are stored.
    fn filled(&self, files: &[StoredFile]) -> String {
        // There are as many files as `read` was told: `fill` is the only way here.
        let known = self.found.places.iter();
        let known = known.filter_map(|place| Some((place, files.get(place.number)?)));
        let mut changes: Vec<(Range<usize>, String)> = known
            .map(|(place, file)| {
                let address = LinkHref::file(file.id).as_str().to_owned();
                (place.address.clone(), address)
            })
            .collect();
        for &PictureSign {
            at,
            number,
            bare_until,
        } in &self.found.pictures
        {
            // A block for a picture shows nothing of a file that is none.
            let is_none = |file: &StoredFile| shown_as(file.kind) == Shown::Link;
            if files.get(number).is_some_and(is_none) {
                // Another `!` before it is text, and must not take the place of this one. Behind a `]`, what is in its
                // brackets could be the name of an address, and would be the one of a link.
                let is_joined = self.markdown[..at].ends_with(['!', ']']);
                let between = if is_joined { SEPARATOR } else { "" };
                changes.push((at..at + 1, between.to_owned()));
                // `[x]` alone can also begin a to-do, or be the name of an address before a `:`. `[x][]` is a link and nothing else.
                changes.extend(bare_until.map(|end| (end..end, "[]".to_owned())));
            }
        }
        changes.sort_by_key(|(range, _)| range.start);
        let mut text = String::with_capacity(self.markdown.len());
        let mut done = 0;
        for (range, new) in changes {
            text.push_str(&self.markdown[done..range.start]);
            text.push_str(&new);
            done = range.end;
        }
        text.push_str(&self.markdown[done..]);
        text
    }
}

/// Texts that name files by what they are called on their page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    pub texts: Vec<String>,
    /// The files that none of the texts shows, for the end of the page.
    pub others: Vec<Block>,
}

/// Puts files into the texts that they came with, in the order in which they came. Each is shown: by a text that names it,
/// or else by one of [`Filled::others`]. Which of them a text shows is read from the text as it is then, and not from what
/// its author wrote: so whatever Markdown makes of it, no file is missing.
///
/// # Errors
///
/// If one of the texts cannot be read, as [`parse`] says.
pub fn fill(texts: &[WithFiles], files: &[StoredFile]) -> Result<Filled, ParseError> {
    let texts: Vec<String> = texts.iter().map(|text| text.filled(files)).collect();
    let mut shown = BTreeSet::new();
    for text in &texts {
        shown.extend(shown_in(text, files)?);
    }
    let others = files.iter().filter(|file| !shown.contains(&file.id));
    let others = others.map(file_block).collect();
    Ok(Filled { texts, others })
}

/// The files that a page with this text shows as what they are. A block for a picture shows nothing of any other file.
fn shown_in(markdown: &str, files: &[StoredFile]) -> Result<BTreeSet<FileId>, ParseError> {
    let shows_nothing = |block: &Block| {
        let BlockContent::Image {
            file_id: Some(id), ..
        } = &block.content
        else {
            return false;
        };
        let mut files = files.iter();
        files.any(|file| file.id == *id && shown_as(file.kind) == Shown::Link)
    };
    let mut blocks = parse(markdown, &Names::default())?.blocks;
    blocks.retain(|block| !shows_nothing(block));
    Ok(links(&blocks).files)
}

/// The number in `file:0`.
fn number(address: &str) -> Option<usize> {
    let digits = address.strip_prefix(SENT_ALONG)?;
    let is_plain = digits == "0" || !digits.starts_with('0');
    let is_number = is_plain && digits.bytes().all(|it| it.is_ascii_digit());
    is_number.then(|| digits.parse().ok()).flatten()
}

/// A link that is being read.
struct Open {
    kind: LinkType,
    number: Option<usize>,
    /// Where it is written, from its `[` or `![` on.
    source: Range<usize>,
    is_picture: bool,
    /// Where its text ends, as far as it has been read.
    text_end: usize,
}

/// What a text says about the files that came with it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    places: Vec<Place>,
    /// Not of a picture inside of a link or of another picture: a page keeps the outer one alone, which would end where the
    /// inner one became a link.
    pictures: Vec<PictureSign>,
}

/// Every address of a file that came with the text: in a link or a picture, or where a link has its address elsewhere
/// (`[map]: file:0`).
fn find(markdown: &str) -> Found {
    let parser = parser(markdown);
    let definitions = parser.reference_definitions().iter();
    let mut places: Vec<Place> = definitions
        .filter_map(|(_, definition)| {
            let number = number(&definition.dest)?;
            let span = definition.span.clone();
            let end = markdown.get(span.clone())?.find("]:")?;
            place(markdown, span.start + end + 2..span.end, number)
        })
        .collect();
    let mut pictures = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    for (event, source) in parser.into_offset_iter() {
        let end = source.end;
        if let Event::Start(
            Tag::Link {
                link_type,
                dest_url,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                ..
            },
        ) = &event
        {
            let is_picture = matches!(event, Event::Start(Tag::Image { .. }));
            open.push(Open::new(*link_type, dest_url, source, is_picture));
            continue;
        }
        if matches!(event, Event::End(TagEnd::Link | TagEnd::Image)) {
            let Some(link) = open.pop() else { continue };
            places.extend(link.place(markdown));
            pictures.extend(link.picture().filter(|_| open.is_empty()));
        }
        if let Some(link) = open.last_mut() {
            link.text_end = link.text_end.max(end.min(link.source.end));
        }
    }
    Found { places, pictures }
}

impl Open {
    fn new(kind: LinkType, address: &str, source: Range<usize>, is_picture: bool) -> Self {
        let begin = if is_picture { "![" } else { "[" };
        Self {
            kind,
            // One that is nothing but its address has no text that could be a name.
            number: number(address)
                .filter(|_| !matches!(kind, LinkType::Autolink | LinkType::Email)),
            text_end: source.start + begin.len(),
            source,
            is_picture,
        }
    }

    /// Where its address is, if that is beside its text.
    fn place(&self, markdown: &str) -> Option<Place> {
        if self.kind != LinkType::Inline {
            return None;
        }
        let after = markdown.get(self.text_end..self.source.end)?;
        let begin = self.text_end + after.find("](")? + 2;
        place(markdown, begin..self.source.end, self.number?)
    }

    /// Its `!`, if it is a picture of a file that came with the text.
    fn picture(&self) -> Option<PictureSign> {
        let (at, number) = (self.source.start, self.number?);
        let bare_until = (self.kind == LinkType::Shortcut).then_some(self.source.end);
        self.is_picture.then_some(PictureSign {
            at,
            number,
            bare_until,
        })
    }
}

/// The address `file:<number>` where it is the first thing in `within`, in `<` and `>` or not. `None` if it is written
/// in another way, such as with a backslash: then it is an address that no link can have, and its file goes to the end.
fn place(markdown: &str, within: Range<usize>, number: usize) -> Option<Place> {
    let text = markdown.get(within.clone())?;
    let address = text.trim_start();
    let address = address.strip_prefix('<').unwrap_or(address);
    let wanted = format!("{SENT_ALONG}{number}");
    let start = within.start + (text.len() - address.len());
    address.starts_with(&wanted).then(|| Place {
        address: start..start + wanted.len(),
        number,
    })
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
