//! The blocks of a page, from what a parser makes of a note: a [`Document`], which knows no program.
//!
//! What a page cannot hold becomes text, and is counted. Every word stays, and in its place: only the pictures
//! in the cells of a table come after the table.

mod budget;
mod color;
mod files;
mod line;
mod table;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use zettel_api::{
    Block, BlockColor, BlockContent, BlockId, CodeLanguage, FileId, HeadingLevel, Icon, ImageAlign,
    ImageWidth, ImportWarning, Indent, Inline, LongLines, PageId, PageTitle, TodoState,
};
use zettel_doc::markdown::picture_width;
use zettel_import::{
    Attachment, Block as Source, CalloutTone, Document, FileRef, HeadingLevel as Level,
    ImageAlign as Side, ImageBlock, ImageSource, ImageWidth as Width, LinkTarget, NoteId,
    Numbering, TaskState, TextBlock, TextKind, TextRun,
};

use self::budget::Budget;
pub(super) use self::budget::Weight;
pub(super) use self::color::nearest as nearest_color;
pub(super) use self::files::{FileContent, Files, WantedFile, change_files};
use super::tally::Tally;

/// Where the links between notes lead.
pub(super) trait Neighbours {
    /// `None` if the note has no page, and gets none.
    fn page(&self, note: &NoteId) -> Option<PageId>;

    /// What that page is called, if it is one of the same export.
    fn title(&self, note: &NoteId) -> Option<PageTitle>;
}

/// What the page of a note depends on beside the note.
#[derive(Clone, Copy)]
pub(super) struct Surroundings<'a> {
    pub(super) notes: &'a dyn Neighbours,
    pub(super) max_file_bytes: u64,
    /// How much memory the blocks may take.
    pub(super) room: usize,
}

/// What is on the page of a note, however much that is.
#[derive(Debug, Default)]
pub(super) struct Draft {
    pub(super) blocks: Vec<Block>,
    pub(super) files: Vec<WantedFile>,
    pub(super) tally: Tally,
    /// What it takes in memory, about.
    pub(super) memory: usize,
    /// It was one page of Zettel before, so it can be one again, however much is on it.
    pub(super) was_a_page: bool,
}

/// Why there are no pages with what is in a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum Unfit {
    #[error("the text does not fit in one document, nor in a few")]
    TooLarge,
    #[error("there is less memory than it takes")]
    NoRoom,
}

/// A page that is being made.
struct Page<'a> {
    notes: &'a dyn Neighbours,
    blocks: Vec<Block>,
    files: Files,
    tally: Tally,
    budget: Budget,
    /// Links whose address is in the text already.
    said: HashSet<*const LinkTarget>,
    /// How many empty cells may still be added.
    fillers: usize,
}

/// The page of a note. `unlinked` are the attachments that go at its end.
pub(super) fn page<'a>(
    document: &Document,
    unlinked: impl IntoIterator<Item = &'a Attachment>,
    around: Surroundings<'_>,
) -> Result<Draft, Unfit> {
    let mut page = Page {
        notes: around.notes,
        blocks: Vec::new(),
        files: Files::new(around.max_file_bytes),
        tally: Tally::default(),
        budget: Budget::within(around.room),
        said: HashSet::new(),
        fillers: table::MOST_FILLERS,
    };
    page.all(&document.blocks, 0);
    for attachment in unlinked {
        page.attachment(attachment);
    }
    page.budget.check()?;
    Ok(Draft {
        memory: page.budget.memory(),
        blocks: page.blocks,
        files: page.files.wanted,
        tally: page.tally,
        was_a_page: false,
    })
}

impl Draft {
    /// Puts a file at the top of a page.
    pub(super) fn begin_with(&mut self, file: WantedFile) {
        let content = BlockContent::File {
            file_id: Some(file.id),
            name: file.name.clone(),
        };
        self.blocks.insert(0, with_id(content, 0));
        self.files.push(file);
    }

    /// Puts the name of a file there that is larger than this server takes.
    pub(super) fn begin_without(&mut self, name: &str) {
        let content = BlockContent::File {
            file_id: None,
            name: name.to_owned(),
        };
        self.blocks.insert(0, with_id(content, 0));
        self.tally.once(ImportWarning::FilesLeftOut);
    }
}

/// The line at the end of a page that says where the note goes on.
pub(super) fn line_to(page_id: PageId) -> Block {
    let says = Inline::Text {
        text: "Goes on in ".to_owned(),
        marks: Vec::new(),
    };
    let text = vec![says, Inline::PageLink { page_id }];
    with_id(BlockContent::Paragraph { text }, 0)
}

pub(super) fn with_id(content: BlockContent, depth: u8) -> Block {
    Block {
        id: Some(BlockId::generate()),
        indent: Indent::try_from(depth).unwrap_or(Indent::MAX),
        content,
    }
}

impl Page<'_> {
    fn push(&mut self, content: BlockContent, depth: u8) {
        self.budget.add_nodes(1);
        if !self.budget.is_spent() {
            self.blocks.push(with_id(content, depth));
        }
    }

    fn all(&mut self, blocks: &[Source], depth: u8) {
        let mut before = None;
        for block in blocks {
            match block {
                Source::Text(text) => self.text_block(text, before, depth),
                Source::Code(code) => {
                    let language = code.language.as_ref();
                    let language =
                        language.map(|it| CodeLanguage::try_from(it.as_str().to_owned()));
                    self.budget.add_bytes(code.text.len());
                    let content = BlockContent::Code {
                        language: language.and_then(Result::ok),
                        long_lines: LongLines::default(),
                        text: code.text.clone(),
                    };
                    self.push(content, depth);
                }
                Source::Divider => self.push(BlockContent::Divider, depth),
                Source::Table(table) => self.table(table, depth),
                Source::Image(image) => self.image(image, depth),
                Source::File(file) => self.file(file, depth),
                Source::Database { note, title } => match self.notes.page(note) {
                    Some(page_id) => {
                        let content = BlockContent::Database {
                            page_id,
                            view_id: None,
                        };
                        self.push(content, depth);
                    }
                    None => self.words(title, depth),
                },
            }
            before = Some(block);
        }
    }

    fn text_block(&mut self, block: &TextBlock, before: Option<&Source>, depth: u8) {
        let text = self.line(&block.line);
        let content = match &block.kind {
            TextKind::Paragraph => BlockContent::Paragraph { text },
            TextKind::Heading(level) => BlockContent::Heading {
                level: self.heading_level(*level),
                text,
            },
            TextKind::Bulleted => BlockContent::Bulleted { text },
            TextKind::Numbered(numbering) => BlockContent::Numbered {
                start: self.start(*numbering, before),
                text,
            },
            TextKind::ToDo(state) => BlockContent::Todo {
                state: match state {
                    TaskState::Done => TodoState::Done,
                    // The parser counts the other states.
                    TaskState::Open | TaskState::Custom(_) => TodoState::Open,
                },
                text,
            },
            TextKind::Toggle => BlockContent::Toggle { text },
            TextKind::Quote => BlockContent::Quote { text },
            TextKind::Callout(tone) => {
                let (icon, color) = callout(*tone);
                BlockContent::Callout {
                    icon: Icon::try_from(icon.to_owned()).ok(),
                    color,
                    text,
                }
            }
            TextKind::Notice { icon, color } => BlockContent::Callout {
                icon: icon.clone().and_then(|icon| Icon::try_from(icon).ok()),
                color: color.and_then(nearest_color).unwrap_or(BlockColor::Grey),
                text,
            },
        };
        self.push(content, depth);
        self.all(&block.children, depth.saturating_add(1));
    }

    fn heading_level(&mut self, level: Level) -> HeadingLevel {
        match level {
            Level::One => HeadingLevel::One,
            Level::Two => HeadingLevel::Two,
            Level::Three => HeadingLevel::Three,
            Level::Four | Level::Five | Level::Six => {
                self.tally.once(ImportWarning::HeadingLevelLost);
                HeadingLevel::Three
            }
        }
    }

    /// The number that an item has to be given. A list that begins at 1 needs none, unless it comes right after
    /// another one.
    fn start(&mut self, numbering: Numbering, before: Option<&Source>) -> Option<u32> {
        let Numbering::StartAt(start) = numbering else {
            return None;
        };
        let goes_on = matches!(
            before,
            Some(Source::Text(TextBlock {
                kind: TextKind::Numbered(_),
                ..
            }))
        );
        match u32::try_from(start) {
            Ok(1) if !goes_on => None,
            Ok(start) => Some(start),
            Err(_negative) => {
                self.tally.once(ImportWarning::FormattingLost);
                Some(0)
            }
        }
    }

    fn file(&mut self, file: &FileRef, depth: u8) {
        let id = self.files.entry(&file.entry, &file.name, &mut self.tally);
        self.file_block(id, &file.name, depth);
    }

    /// One that has no room on the page leaves its name.
    fn file_block(&mut self, id: Option<FileId>, name: &str, depth: u8) {
        if id.is_none() {
            return self.words(name, depth);
        }
        self.budget.add_bytes(name.len());
        let content = BlockContent::File {
            file_id: id,
            name: name.to_owned(),
        };
        self.push(content, depth);
    }

    /// A paragraph that says this.
    fn words(&mut self, words: &str, depth: u8) {
        let mut text = Vec::new();
        self.text(words, Vec::new(), &mut text);
        if !text.is_empty() {
            self.push(BlockContent::Paragraph { text }, depth);
        }
    }

    /// An attachment that no page shows, at the end of the page of its note.
    fn attachment(&mut self, attachment: &Attachment) {
        let Some(entry) = &attachment.data_file else {
            return;
        };
        let name = &attachment.title;
        let id = self.files.entry(entry, name, &mut self.tally);
        if id.is_none() || &*attachment.role != "image" {
            return self.file_block(id, name, 0);
        }
        self.picture(id, name, None, ImageAlign::Start, 0);
    }

    fn picture(
        &mut self,
        id: Option<FileId>,
        alt: &str,
        width: Option<ImageWidth>,
        align: ImageAlign,
        depth: u8,
    ) {
        self.budget.add_bytes(alt.len());
        let content = BlockContent::Image {
            file_id: id,
            alt: alt.to_owned(),
            width,
            align,
        };
        self.push(content, depth);
    }

    /// A picture, and after it where a click on it led and its caption.
    fn image(&mut self, image: &ImageBlock, depth: u8) {
        match &image.source {
            ImageSource::Archive(file) => {
                let id = self.files.entry(&file.entry, &file.name, &mut self.tally);
                self.stored_image(id, image, &file.name, depth);
            }
            ImageSource::Embedded(embedded) => match STANDARD.decode(embedded.base64()) {
                Ok(bytes) => {
                    let mime = embedded.format().mime();
                    let name = format!("image.{}", mime.rsplit('/').next().unwrap_or("png"));
                    let content = FileContent::Embedded(bytes);
                    let id = self.files.add(content, &name, &mut self.tally);
                    self.stored_image(id, image, &name, depth);
                }
                Err(_damaged) => {
                    self.tally.tell(ImportWarning::MissingImage, &image.alt, 1);
                    self.words(&image.alt, depth);
                }
            },
            ImageSource::Remote(url) => {
                self.tally.once(ImportWarning::RemoteImageAsLink);
                let link = Arc::new(LinkTarget::External(url.clone()));
                let alt = image.alt.trim();
                let text = self.line(&[zettel_import::Inline::Text(TextRun {
                    text: if alt.is_empty() { url.as_str() } else { alt }.to_owned(),
                    marks: zettel_import::Marks::default(),
                    link: Some(link),
                })]);
                self.push(BlockContent::Paragraph { text }, depth);
            }
        }
        if let Some(link) = &image.link {
            let text = self.link_line(link);
            self.push(BlockContent::Paragraph { text }, depth);
        }
        self.caption_block(&image.caption, depth);
    }

    fn stored_image(&mut self, id: Option<FileId>, image: &ImageBlock, name: &str, depth: u8) {
        if id.is_none() {
            let alt = image.alt.trim();
            return self.words(if alt.is_empty() { name } else { alt }, depth);
        }
        let align = image.align.map_or(ImageAlign::Start, side);
        self.picture(id, &image.alt, image.width.map(percent), align, depth);
    }

    fn caption_block(&mut self, caption: &[zettel_import::Inline], depth: u8) {
        let text: Vec<Inline> = self.caption(caption);
        if !text.is_empty() {
            self.push(BlockContent::Paragraph { text }, depth);
        }
    }
}

fn callout(tone: CalloutTone) -> (&'static str, BlockColor) {
    match tone {
        CalloutTone::Note => ("ℹ️", BlockColor::Blue),
        CalloutTone::Tip => ("💡", BlockColor::Green),
        CalloutTone::Important => ("❗", BlockColor::Violet),
        CalloutTone::Warning => ("⚠️", BlockColor::Amber),
        CalloutTone::Caution => ("🛑", BlockColor::Rose),
    }
}

/// Text of Trilium begins on the left.
fn side(align: Side) -> ImageAlign {
    match align {
        Side::Left => ImageAlign::Start,
        Side::Center => ImageAlign::Center,
        Side::Right => ImageAlign::End,
    }
}

/// The nearest width that a picture can have.
fn percent(width: Width) -> ImageWidth {
    match width {
        Width::Pixels(pixels) => picture_width(pixels.into()),
        Width::Percent(percent) => {
            let (least, most) = (ImageWidth::MIN.get(), ImageWidth::MAX.get());
            let percent = percent.clamp(least, most);
            ImageWidth::try_from(percent).unwrap_or(ImageWidth::MAX)
        }
    }
}
