//! Places in a [`super::NoteTree`].

/// The place of a note in the list of notes. Lists with one item per note use it too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NoteIndex(u32);

/// The place of an attachment: that of its note, and its position there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AttachmentIndex {
    note: NoteIndex,
    position: u32,
}

impl NoteIndex {
    /// The place that the next item of a list will have.
    pub(super) fn after<T>(items: &[T]) -> Self {
        Self(small(items.len()))
    }

    /// The item at this place.
    pub(crate) fn of<T>(self, items: &[T]) -> Option<&T> {
        items.get(self.get())
    }

    pub(crate) fn get(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }

    /// The place of an attachment of this note.
    pub(crate) fn attachment(self, position: usize) -> AttachmentIndex {
        AttachmentIndex {
            note: self,
            position: small(position),
        }
    }
}

impl AttachmentIndex {
    pub(super) fn note(self) -> NoteIndex {
        self.note
    }

    pub(super) fn position(self) -> usize {
        usize::try_from(self.position).unwrap_or(usize::MAX)
    }
}

/// A place as it is kept: there are far fewer notes and attachments than this can count.
pub(super) fn small(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}
