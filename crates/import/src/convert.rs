//! Reading and converting one note's content.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::{Read, Seek};
use std::sync::Arc;

use crate::archive::{Archive, ArchiveError, EntryPath, EntryState};
use crate::document::{Block, CodeBlock, Document, FileRef, FileSource, ImageBlock, ImageSource};
use crate::error::ImportError;
use crate::html;
use crate::language::CodeLanguage;
use crate::links::Links;
use crate::listed::Listed;
use crate::map;
use crate::plan::{Content, Plan};
use crate::report::{SkipReason, UnresolvedLink};
use crate::special;
use crate::text::shorten;
use crate::tree::{Attachment, Note, NoteId, NoteIndex, NoteTree, NoteType, Relations};
use crate::warning::{ContentLoss, CountedWarning, LossKind, Warning};

/// One note's content, ready to be written as a page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConvertedNote {
    /// The content.
    pub document: Document,
    /// What differs from the original.
    pub warnings: Vec<CountedWarning>,
    /// The content that is missing from the document, added up by what it is.
    pub losses: Vec<ContentLoss>,
    /// Links that became plain text, because their target is not in the export or is skipped.
    /// Every link to a note that is still in the document leads to a note that is imported, or to one that
    /// [`crate::Export::know`] was told of.
    pub unresolved_links: Listed<UnresolvedLink>,
}

/// How much memory the text of a note takes for each byte of it, with its copies: beside what is made of its markup.
const ROOM_PER_BYTE: usize = 6;

/// What any note may take, however short.
const LEAST_ROOM: usize = 256 << 10;

/// Everything but the archive that converting a note depends on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Context<'a> {
    pub(crate) tree: &'a NoteTree,
    pub(crate) plan: &'a Plan,
    pub(crate) relations: &'a Relations,
    pub(crate) elsewhere: &'a HashSet<NoteId>,
    pub(crate) max_body_bytes: u64,
    /// How much memory the conversion may take.
    pub(crate) room: usize,
}

/// Converts the note at an index of the tree, or says why it is skipped.
pub(crate) fn convert<R: Read + Seek>(
    note: &Note,
    index: NoteIndex,
    context: Context<'_>,
    archive: &mut Archive<R>,
) -> Result<Result<ConvertedNote, SkipReason>, ImportError> {
    let content = match context.plan.get(index) {
        Ok(content) => content,
        Err(reason) => return Ok(Err(reason)),
    };
    let is_read = is_read(content, note, archive, context.max_body_bytes);
    let path = note.data_file.as_ref().filter(|_| is_read);
    let bytes = path.and_then(|path| archive.size_of(path));
    let for_text = usize::try_from(bytes.unwrap_or_default()).unwrap_or(usize::MAX);
    let for_text = for_text
        .saturating_mul(ROOM_PER_BYTE)
        .saturating_add(LEAST_ROOM);
    let Some(room) = context.room.checked_sub(for_text) else {
        return Err(ImportError::NoRoom { needs: for_text });
    };
    let body = match is_read {
        true => read(note, archive, context.max_body_bytes)?,
        false => Body::default(),
    };
    let has_text = !body.text.trim().is_empty();
    let size_of = |path: &EntryPath| size_there(archive, path);
    let is_imported = |note: NoteIndex| context.plan.is_imported(note);
    let links = Links::new(
        context.tree,
        note,
        &size_of,
        &is_imported,
        context.elsewhere,
    );
    let converted = match made(content, note, (body.text, is_read), (&links, context, room)) {
        Ok(Some(converted)) => converted,
        Ok(None) => return Ok(Err(SkipReason::MissingFile)),
        Err(NoRoom) => {
            let needs = context.room.saturating_mul(2);
            return Err(ImportError::NoRoom { needs });
        }
    };
    // The exported page has the full title as a heading, which is kept if it differs.
    let has_heading = content == Content::Html && has_text;
    let mut converted = finish(note, converted, body.warning);
    if matches!(content, Content::WebPage | Content::Rendered) {
        let typed = typed(note, archive);
        converted.document.blocks.extend(typed);
    }
    let losses = note.oddities.iter().flat_map(|odd| &odd.losses);
    for loss in losses {
        if loss.kind != LossKind::Title || !has_heading {
            ContentLoss::add(&mut converted.losses, loss.kind, loss.count);
        }
    }
    ContentLoss::add(
        &mut converted.losses,
        LossKind::Attachments,
        attachments_without_content(note, archive),
    );
    Ok(Ok(converted))
}

/// Whether the content of a note is read, and not only looked up. A drawing can have pictures in it, and be longer than
/// any text.
fn is_read<R>(content: Content, note: &Note, archive: &Archive<R>, max_body_bytes: u64) -> bool {
    match content {
        Content::Html | Content::Code | Content::Diagram | Content::Search => true,
        Content::File | Content::WebPage | Content::Rendered => false,
        Content::Drawing | Content::RelationMap => {
            let size = note.data_file.as_ref();
            let size = size.and_then(|path| archive.size_of(path));
            let most = match content == Content::RelationMap {
                true => max_body_bytes.min(map::MOST_BYTES),
                false => max_body_bytes,
            };
            // A map without a file is an empty page. The plan has left out every drawing without one.
            size.is_none_or(|size| size <= most)
        }
    }
}

/// The nodes in the markup take more memory than there is.
struct NoRoom;

/// What becomes of the content of a note, which is `text` if it was read. `None` if its file is not there.
fn made(
    content: Content,
    note: &Note,
    (text, is_read): (String, bool),
    (links, context, room): (&Links<'_>, Context<'_>, usize),
) -> Result<Option<ConvertedNote>, NoRoom> {
    Ok(match content {
        Content::Html => Some(html::convert(&text, note, links, room).ok_or(NoRoom)?),
        Content::Code => Some(code(note, text)),
        Content::File => file(note, links).map(only),
        Content::Diagram => Some(special::diagram(text)),
        Content::Search => Some(special::search(note, text)),
        Content::WebPage => Some(special::web_page(note, links)),
        Content::Rendered => Some(special::rendered(note, links)),
        Content::Drawing => special::drawing(note, &text, links),
        Content::RelationMap => {
            if text.len().saturating_mul(map::ROOM_PER_BYTE) > room {
                return Err(NoRoom);
            }
            let around = (context.tree, context.relations);
            map::page(note, is_read.then_some(&*text), links, around)
        }
    })
}

/// What was in a note before it came to show something else, as a file: Trilium keeps that, and shows it nowhere.
fn typed<R>(note: &Note, archive: &Archive<R>) -> Option<Block> {
    let entry = note.data_file.clone()?;
    // Without any it writes nothing, or an empty object.
    let has_any = archive.size_of(&entry).is_some_and(|size| size > 2);
    has_any.then(|| {
        let name = entry.file_name().to_owned();
        Block::File(Arc::new(FileRef {
            entry,
            source: FileSource::Note(note.id.clone()),
            name,
            mime: note.mime.to_string(),
        }))
    })
}

/// How large a file is that can be read.
pub(crate) fn size_there<R>(archive: &Archive<R>, path: &EntryPath) -> Option<u64> {
    archive.size_of(path).filter(|_| is_there(archive, path))
}

fn is_there<R>(archive: &Archive<R>, path: &EntryPath) -> bool {
    matches!(archive.state(path, u64::MAX), EntryState::Present { .. })
}

fn attachments_without_content<R>(note: &Note, archive: &Archive<R>) -> usize {
    let has_content = |attachment: &&Attachment| {
        let path = attachment.data_file.as_ref();
        path.is_some_and(|path| is_there(archive, path))
    };
    note.attachments.len() - note.attachments.iter().filter(has_content).count()
}

fn only(block: Block) -> ConvertedNote {
    ConvertedNote {
        document: Document {
            blocks: vec![block],
        },
        ..ConvertedNote::default()
    }
}

/// Whatever it did in Trilium: code is only read here.
fn code(note: &Note, text: String) -> ConvertedNote {
    let ran = note.is_script && !text.is_empty();
    let warning = ran.then(|| CountedWarning::once(Warning::ScriptAsCode));
    ConvertedNote {
        warnings: warning.into_iter().collect(),
        ..only(Block::Code(CodeBlock {
            language: CodeLanguage::from_mime(&note.mime),
            text,
        }))
    }
}

fn file(note: &Note, links: &Links<'_>) -> Option<Block> {
    let file = links.note_file(note)?;
    Some(match note.note_type == NoteType::Image {
        true => Block::Image(ImageBlock {
            source: ImageSource::Archive(file),
            alt: note.title.to_string(),
            caption: Vec::new(),
            width: None,
            align: None,
            link: None,
        }),
        false => Block::File(file),
    })
}

/// Adds the warnings that are about the note rather than its markup.
fn finish(note: &Note, mut converted: ConvertedNote, body: Option<Warning>) -> ConvertedNote {
    let layout = note
        .oddities
        .as_ref()
        .and_then(|odd| odd.view.as_deref())
        .filter(|_| note.note_type == NoteType::Book)
        .map(|view| Warning::CollectionLayoutLost {
            view: shorten(view),
        });
    for warning in body.into_iter().chain(layout) {
        if let Some(kind) = warning.loss() {
            ContentLoss::add(&mut converted.losses, kind, 1);
        }
        converted.warnings.push(CountedWarning::once(warning));
    }
    converted
}

/// A note's text, with anything worth reporting about reading it.
#[derive(Debug, Default)]
struct Body {
    text: String,
    warning: Option<Warning>,
}

/// Reads a text or code note's file. A note without one is empty, not an error: that is how a
/// note that only groups others is exported. A damaged file leaves the note empty as well, with a
/// warning, so that the notes below it keep their place.
fn read<R: Read + Seek>(
    note: &Note,
    archive: &mut Archive<R>,
    max_body_bytes: u64,
) -> Result<Body, ImportError> {
    let empty = |warning| Body {
        text: String::new(),
        warning: Some(warning),
    };
    let Some(path) = &note.data_file else {
        let warning = note
            .oddities
            .as_ref()
            .and_then(|odd| odd.unusable_file.as_deref())
            .map(|name| Warning::UnusableFile { name: name.into() });
        return Ok(Body {
            warning,
            ..Body::default()
        });
    };
    match archive.read(path, max_body_bytes) {
        Ok(bytes) => Ok(decode(&bytes)),
        Err(ArchiveError::NotFound { path }) => Ok(empty(Warning::MissingFile { path })),
        // The last one is a damaged header of this entry: the archive itself opened fine.
        Err(
            ArchiveError::Corrupt { .. }
            | ArchiveError::Unsupported { .. }
            | ArchiveError::Invalid { .. },
        ) => Ok(empty(Warning::DamagedContent)),
        Err(error) => Err(error.into()),
    }
}

fn decode(bytes: &[u8]) -> Body {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let is_damaged = matches!(text, Cow::Owned(_)) || text.contains('\0');
    Body {
        warning: is_damaged.then_some(Warning::InvalidUtf8),
        // Postgres cannot store a NUL.
        text: text.replace('\0', "\u{FFFD}"),
    }
}
