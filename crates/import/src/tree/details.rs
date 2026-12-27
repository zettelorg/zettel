//! Texts and lists in the metadata, and the budget that keeps hostile metadata from growing.

use std::collections::HashSet;
use std::sync::Arc;

use super::json::Fields;
use super::{Attachment, AttachmentId, MetaError};
use crate::archive::PathProblem;
use crate::text::cut;
use crate::warning::Warning;

/// Longest MIME type. The standard allows 127 characters on each side of the slash.
const MAX_MIME_BYTES: usize = 255;

const ATTACHMENT_FIELDS: &[&str] = &["attachmentId", "title", "role", "mime", "dataFileName"];

/// What a text takes beside its bytes: where it is, how often it is used, and what the allocator rounds up.
const TEXT_BYTES: usize = 48;

/// What may still be added to the tree, in bytes of memory. It is an estimate that is rather too high.
#[derive(Debug)]
pub(super) struct Budget {
    left: usize,
    /// Texts that many notes have in common, such as the names of their types.
    words: HashSet<Arc<str>>,
}

impl Budget {
    pub(super) fn new(bytes: usize) -> Self {
        Self {
            left: bytes,
            words: HashSet::new(),
        }
    }

    pub(super) fn left(&self) -> usize {
        self.left
    }

    pub(super) fn spend(&mut self, bytes: usize) -> Result<(), MetaError> {
        self.left = self
            .left
            .checked_sub(bytes)
            .ok_or(MetaError::TooManyDetails)?;
        Ok(())
    }

    /// Something that was paid for is gone.
    pub(super) fn give_back(&mut self, bytes: usize) {
        self.left = self.left.saturating_add(bytes);
    }

    pub(super) fn text(&mut self, text: &str) -> Result<(), MetaError> {
        self.spend(text.len() + TEXT_BYTES)
    }

    /// A text that may be there already.
    pub(super) fn word(&mut self, word: &str) -> Result<Arc<str>, MetaError> {
        self.spend(size_of::<Arc<str>>())?;
        if let Some(known) = self.words.get(word) {
            return Ok(Arc::clone(known));
        }
        self.text(word)?;
        let word: Arc<str> = word.into();
        self.words.insert(Arc::clone(&word));
        Ok(word)
    }
}

/// Text fields cut to their limits, with the warnings that calls for.
#[derive(Debug)]
pub(super) struct Texts {
    max_title_chars: usize,
    warnings: Vec<Warning>,
}

/// Most warnings about the metadata of one note.
const MAX_WARNINGS_PER_NOTE: usize = 50;

impl Texts {
    pub(super) fn new(max_title_chars: usize) -> Self {
        Self {
            max_title_chars,
            warnings: Vec::new(),
        }
    }

    pub(super) fn warn(&mut self, warning: Warning) {
        if self.warnings.len() < MAX_WARNINGS_PER_NOTE {
            self.warnings.push(warning);
        } else if self.warnings.len() == MAX_WARNINGS_PER_NOTE {
            self.warnings.push(Warning::Truncated);
        }
    }

    pub(super) fn into_warnings(self) -> Vec<Warning> {
        self.warnings
    }

    /// A title or prefix. Trilium accepts line breaks and any length; a page title is one line.
    pub(super) fn title(&mut self, fields: &Fields<'_>, name: &str) -> String {
        let mut title = fields.text(name).unwrap_or_default();
        if title.contains(char::is_control) {
            title = title.replace(char::is_control, " ").trim().to_owned();
            self.warn(Warning::TitleCleaned);
        }
        if let Some(start) = cut(&title, self.max_title_chars) {
            title = start.trim_end().to_owned();
            self.warn(Warning::TitleShortened);
        }
        title
    }

    /// Whether the title of this entry has to be cut.
    pub(super) fn is_title_cut(&self, fields: &Fields<'_>) -> bool {
        let title = fields.text("title").unwrap_or_default();
        cut(title.trim(), self.max_title_chars).is_some()
    }

    /// An overlong type is dropped rather than cut: a part of one means something else.
    pub(super) fn mime(
        &mut self,
        fields: &Fields<'_>,
        budget: &mut Budget,
    ) -> Result<Arc<str>, MetaError> {
        let mut mime = fields.text("mime").unwrap_or_default();
        if mime.len() > MAX_MIME_BYTES {
            self.warn(Warning::InvalidMimeType);
            mime.clear();
        }
        budget.word(&mime)
    }

    pub(super) fn file_problem(&mut self, name: &str, problem: PathProblem) {
        self.warn(Warning::InvalidFileName {
            name: crate::text::shorten(name),
            problem,
        });
    }
}

/// What a file or a folder is called.
pub(super) type Name = Option<Box<str>>;

/// How much memory a name takes, with the place where it is.
pub(super) fn name_bytes(name: &Name) -> usize {
    size_of::<Name>() + name.as_deref().map_or(0, |name| name.len() + TEXT_BYTES)
}

/// An attachment without its file, which depends on the note's folder, and what that is called. `None` if it is
/// malformed.
pub(super) fn attachment(
    item: &str,
    texts: &mut Texts,
    budget: &mut Budget,
) -> Result<Option<(Attachment, Name)>, MetaError> {
    let Some(fields) = Fields::read(item, ATTACHMENT_FIELDS) else {
        return Ok(None);
    };
    let id = fields.text("attachmentId");
    let Some(id) = id.and_then(|id| AttachmentId::parse(&id).ok()) else {
        return Ok(None);
    };
    let attachment = Attachment {
        // Most pictures are called the same.
        title: budget.word(&texts.title(&fields, "title"))?,
        role: budget.word(&fields.short_text("role"))?,
        mime: texts.mime(&fields, budget)?,
        data_file: None,
        id,
    };
    let file_name: Name = fields.text("dataFileName").map(Into::into);
    // Twice what it is found by, its id and its file: a table of these has room to grow.
    let found = 2 * size_of::<[(AttachmentId, [u32; 3]); 2]>();
    budget.spend(size_of::<Attachment>() + found)?;
    budget.text(attachment.id.as_str())?;
    budget.spend(name_bytes(&file_name))?;
    Ok(Some((attachment, file_name)))
}
