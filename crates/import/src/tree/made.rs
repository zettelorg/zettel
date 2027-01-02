//! A tree that no metadata describes: that of another program, whose reader has found out what is where.

use std::collections::HashMap;

use percent_encoding::percent_decode_str;

use super::{
    Attachment, AttachmentId, BodyFormat, Note, NoteId, NoteIndex, NoteTree, NoteType, PathTarget,
};
use crate::archive::EntryPath;
use crate::listed::Listed;

/// A page as it is found.
#[derive(Debug)]
pub(crate) struct MadeNote {
    pub(crate) id: NoteId,
    /// By its place, which comes before its own.
    pub(crate) parent: Option<usize>,
    pub(crate) title: String,
    pub(crate) format: BodyFormat,
    pub(crate) text: Option<EntryPath>,
    /// What else in the archive is the same page.
    pub(crate) also: Vec<EntryPath>,
    /// Its files, each with an id that is the same in each export.
    pub(crate) files: Vec<(AttachmentId, EntryPath)>,
}

/// What a note takes beside its texts.
pub(crate) const PER_NOTE: usize = 2 * size_of::<Note>() + 256;
pub(crate) const PER_FILE: usize = 2 * size_of::<Attachment>() + 256;

const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "svg"];

fn attachment(id: AttachmentId, file: EntryPath) -> Attachment {
    let name = percent_decode_str(file.file_name()).decode_utf8_lossy();
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let is_picture = PICTURES
        .iter()
        .any(|known| ending.eq_ignore_ascii_case(known));
    Attachment {
        id,
        role: if is_picture { "image" } else { "file" }.into(),
        mime: "".into(),
        title: (&*name).into(),
        data_file: Some(file),
    }
}

impl NoteTree {
    /// The tree of these pages, parents before their children. `held_bytes` is what it takes.
    pub(crate) fn made(made: Vec<MadeNote>, held_bytes: usize) -> Self {
        let mut notes: Vec<Note> = Vec::with_capacity(made.len());
        let (mut note_index, mut path_index) = (HashMap::new(), HashMap::new());
        let mut attachment_index = HashMap::new();
        for one in made {
            let index = NoteIndex::after(&notes);
            let paths = one.text.iter().cloned().chain(one.also);
            path_index.extend(paths.map(|path| (path, PathTarget::Note(index))));
            for (position, (id, file)) in one.files.iter().enumerate() {
                let position = index.attachment(position);
                attachment_index.entry(id.clone()).or_insert(position);
                path_index.insert(file.clone(), PathTarget::Attachment(position));
            }
            let parent = one.parent.and_then(|parent| notes.get(parent));
            let parent = parent.map(|parent| parent.id.clone());
            note_index.entry(one.id.clone()).or_insert(index);
            let attachments = one.files.into_iter();
            notes.push(Note {
                id: one.id,
                parent,
                title: one.title.into(),
                prefix: None,
                note_type: NoteType::Text,
                mime: "text/html".into(),
                format: one.format,
                labels: Box::default(),
                other_attributes: 0,
                is_script: false,
                attachments: attachments.map(|(id, file)| attachment(id, file)).collect(),
                data_file: one.text,
                oddities: None,
                entry: 0,
                raw_bytes: 0,
            });
        }
        Self {
            app_version: None,
            census: notes.len(),
            notes,
            clones: Vec::new(),
            rejected: Vec::new(),
            warnings: Listed::default(),
            held_bytes,
            note_index,
            path_index,
            attachment_index,
        }
    }
}
