//! What one entry of the metadata says, as far as it can be read without those above it.

use super::attribute::Attributes;
use super::details::{self, Budget, Name, Texts, name_bytes};
use super::index::small;
use super::json::{Fields, Walk, each_item};
use super::stream::{Children, Entry};
use super::{Attachment, BodyFormat, MetaError, Note, NoteId, NoteType};
use crate::text::shorten;
use crate::warning::{ContentLoss, LossKind, Warning};

const FIELDS: &[&str] = &[
    "noteId",
    "isClone",
    "noImport",
    "title",
    "prefix",
    "type",
    "mime",
    "format",
    "dataFileName",
    "dirFileName",
    "attributes",
    "attachments",
];

/// An entry of the metadata, taken for itself.
#[derive(Debug)]
pub(super) struct Draft {
    pub(super) parent: Option<u32>,
    pub(super) children: Children,
    pub(super) kind: DraftKind,
}

#[derive(Debug)]
pub(super) enum DraftKind {
    /// It is no object.
    Malformed,
    /// A navigation page or a stylesheet, which the exporter adds for browsing.
    Extra,
    /// It has no usable id.
    Nameless(Box<Nameless>),
    Note(DraftNote),
}

/// An entry that would be a note if it had an id.
#[derive(Debug)]
pub(super) struct Nameless {
    /// What is written in the place of the id.
    pub(super) id: String,
    pub(super) title: Box<str>,
    pub(super) note_type: NoteType,
    pub(super) folder_name: Name,
}

/// An entry that stands for a note, or for a further place of one.
#[derive(Debug)]
pub(super) struct DraftNote {
    /// The note, but for its parent and for where its files are.
    pub(super) note: Box<Note>,
    pub(super) is_clone: bool,
    pub(super) file_name: Name,
    pub(super) folder_name: Name,
    /// Those of the attachments, in their order.
    pub(super) attachment_files: Vec<Name>,
    pub(super) warnings: Vec<Warning>,
}

impl DraftNote {
    /// How much memory the names in it take, which nobody needs once the paths are known.
    pub(super) fn names_bytes(&self) -> usize {
        let files = self.attachment_files.iter();
        let all = files.chain([&self.file_name, &self.folder_name]);
        all.map(name_bytes).sum()
    }
}

/// Reads entries, as far as the budget goes.
pub(super) struct Drafter {
    pub(super) budget: Budget,
    pub(super) max_title_chars: usize,
}

impl Drafter {
    pub(super) fn draft(&mut self, entry: &Entry) -> Result<Draft, MetaError> {
        self.budget.spend(size_of::<Draft>())?;
        let kind = match Fields::read(&entry.json, FIELDS) {
            None => DraftKind::Malformed,
            // The flag is only believed if nothing is lost by it.
            Some(fields)
                if fields.is_set("noImport")
                    && fields.get("noteId").is_none()
                    && entry.children == Children::None =>
            {
                DraftKind::Extra
            }
            Some(fields) => self.entry(&fields, entry)?,
        };
        Ok(Draft {
            parent: entry.parent.map(small),
            children: entry.children,
            kind,
        })
    }

    fn entry(&mut self, fields: &Fields<'_>, entry: &Entry) -> Result<DraftKind, MetaError> {
        let written = fields.text("noteId").unwrap_or_default();
        if let Ok(id) = NoteId::parse(&written) {
            return self.note(id, fields, entry).map(DraftKind::Note);
        }
        let nameless = Nameless {
            id: shorten(&written),
            title: Texts::new(self.max_title_chars)
                .title(fields, "title")
                .into(),
            note_type: NoteType::from_export(&fields.short_text("type")),
            folder_name: fields.text("dirFileName").map(Into::into),
        };
        self.budget.spend(size_of::<Nameless>())?;
        self.budget.text(&nameless.id)?;
        self.budget.text(&nameless.title)?;
        self.budget
            .text(nameless.folder_name.as_deref().unwrap_or_default())?;
        Ok(DraftKind::Nameless(Box::new(nameless)))
    }

    fn note(
        &mut self,
        id: NoteId,
        fields: &Fields<'_>,
        entry: &Entry,
    ) -> Result<DraftNote, MetaError> {
        let mut texts = Texts::new(self.max_title_chars);
        let mut losses = Vec::new();
        ContentLoss::add(
            &mut losses,
            LossKind::Title,
            usize::from(texts.is_title_cut(fields)),
        );
        let malformed = usize::from(entry.children == Children::Malformed);
        ContentLoss::add(&mut losses, LossKind::Children, malformed);
        let (attachments, attachment_files) = self.attachments(fields, &mut texts, &mut losses)?;
        let title = texts.title(fields, "title");
        let prefix = Some(texts.title(fields, "prefix")).filter(|prefix| !prefix.is_empty());
        let mime = texts.mime(fields, &mut self.budget)?;
        let mut attributes = self.attributes(fields, &mut texts)?;
        attributes.oddities.losses = losses;
        let oddities = Some(attributes.oddities).filter(|odd| *odd != super::Oddities::default());
        let draft = DraftNote {
            is_clone: fields.is_set("isClone"),
            file_name: fields.text("dataFileName").map(Into::into),
            folder_name: fields.text("dirFileName").map(Into::into),
            attachment_files,
            warnings: texts.into_warnings(),
            note: Box::new(Note {
                id,
                parent: None,
                title: title.into(),
                prefix: prefix.map(Into::into),
                note_type: NoteType::from_export(&fields.short_text("type")),
                mime,
                format: match fields.text("format") {
                    Some(other) if other != "html" => BodyFormat::Other(shorten(&other)),
                    Some(_) | None => BodyFormat::Html,
                },
                labels: attributes.labels.into(),
                other_attributes: attributes.others,
                is_script: attributes.is_script,
                attachments: attachments.into(),
                data_file: None,
                oddities: oddities.map(Box::new),
                entry: small(entry.number),
                raw_bytes: small(entry.json.len()),
            }),
        };
        self.pay_for(&draft)?;
        Ok(draft)
    }

    fn pay_for(&mut self, draft: &DraftNote) -> Result<(), MetaError> {
        // Twice what is found by its id and by its file: a table of these has room to grow.
        let found = 2 * size_of::<[(NoteId, [u32; 3]); 2]>();
        self.budget.spend(size_of::<Note>() + found)?;
        self.budget
            .spend(name_bytes(&draft.file_name) + name_bytes(&draft.folder_name))?;
        self.budget.spend(size_of_val(&*draft.warnings))?;
        let note = &draft.note;
        if note.oddities.is_some() {
            self.budget.spend(size_of::<super::Oddities>())?;
        }
        let texts = [
            Some(note.id.as_str()),
            Some(&*note.title),
            note.prefix.as_deref(),
        ];
        for text in texts.into_iter().flatten() {
            self.budget.text(text)?;
        }
        Ok(())
    }

    fn attributes(
        &mut self,
        fields: &Fields<'_>,
        texts: &mut Texts,
    ) -> Result<Attributes, MetaError> {
        let mut attributes = Attributes::default();
        let is_list = list(fields, "attributes", |item| {
            attributes.add(item, &mut self.budget)
        })?;
        attributes.malformed += usize::from(!is_list);
        if attributes.malformed > 0 {
            let count = attributes.malformed;
            texts.warn(Warning::MalformedAttributes { count });
        }
        Ok(attributes)
    }

    fn attachments(
        &mut self,
        fields: &Fields<'_>,
        texts: &mut Texts,
        losses: &mut Vec<ContentLoss>,
    ) -> Result<(Vec<Attachment>, Vec<Name>), MetaError> {
        let (mut attachments, mut files) = (Vec::new(), Vec::new());
        let mut malformed = 0;
        let is_list = list(fields, "attachments", |item| {
            match details::attachment(item, texts, &mut self.budget)? {
                Some((attachment, file)) => {
                    attachments.push(attachment);
                    files.push(file);
                }
                None => malformed += 1,
            }
            Ok(())
        })?;
        malformed += usize::from(!is_list);
        if malformed > 0 {
            ContentLoss::add(losses, LossKind::Attachments, malformed);
            texts.warn(Warning::MalformedAttachments { count: malformed });
        }
        Ok((attachments, files))
    }
}

/// Visits the items of a list. Returns whether it is one; there need not be any.
fn list(
    fields: &Fields<'_>,
    name: &str,
    mut visit: impl FnMut(&str) -> Result<(), MetaError>,
) -> Result<bool, MetaError> {
    let Some(list) = fields.get(name) else {
        return Ok(true);
    };
    match each_item(list, |item| visit(item.get())) {
        Walk::Done => Ok(true),
        Walk::NotAnArray => Ok(false),
        Walk::Stopped(error) => Err(error),
    }
}
