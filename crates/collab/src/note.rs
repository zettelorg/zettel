//! Text that was deleted unseen, from when that is noticed until it is on the page again.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use zettel_doc::engine::{ClientId, Remains, UnseenText};

/// Which text was found to be deleted unseen: the client that wrote it, and the clock of its first
/// character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteKey {
    pub client: ClientId,
    pub clock: u64,
}

/// Text that was deleted unseen and is not on the page again yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// It stays the same when the text gets shorter, because its author has deleted a part of it.
    pub key: NoteKey,
    pub text: UnseenText,
}

impl From<UnseenText> for Note {
    fn from(text: UnseenText) -> Self {
        let key = NoteKey {
            client: text.client,
            clock: text.clock(),
        };
        Self { key, text }
    }
}

/// What a batch does to a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteChange {
    /// Remember this text, in place of what was remembered under its key.
    Keep(Note),
    /// It is on the page again.
    Forget(NoteKey),
}

/// What an update does to a note. It is as small as what the update says, however long the text is.
#[derive(Debug, Clone)]
pub(crate) enum NoteStep {
    New(NoteKey, Remains),
    /// These clocks are gone from it, and there is something left.
    Less(NoteKey, Vec<Range<u64>>),
    Gone(NoteKey),
}

impl NoteStep {
    /// The memory that it takes.
    pub(crate) fn bytes(&self) -> usize {
        size_of::<Self>()
            + match self {
                Self::New(_, text) => text.bytes(),
                Self::Less(_, clocks) => clocks.capacity() * size_of::<Range<u64>>(),
                Self::Gone(_) => 0,
            }
    }
}

/// The notes that the database has, or will have when everything before some group is stored. Their
/// texts are the ones that the room has as well.
#[derive(Debug, Default, Clone)]
pub(crate) struct NoteBook(BTreeMap<NoteKey, Remains>);

impl NoteBook {
    pub(crate) fn new(notes: &[Note]) -> Self {
        let notes = notes.iter();
        Self(
            notes
                .map(|note| (note.key, Remains::new(note.text.clone())))
                .collect(),
        )
    }

    /// Goes on by these steps. Those that it has done before do nothing, and neither does one for a note
    /// that is not in here: nothing is ever said about a text that is not known.
    pub(crate) fn follow<'a>(&mut self, steps: impl Iterator<Item = &'a NoteStep>) -> NotesAfter {
        let mut touched = BTreeSet::new();
        for step in steps {
            match step {
                NoteStep::New(key, text) => {
                    self.0.insert(*key, text.clone());
                    touched.insert(*key);
                }
                NoteStep::Less(key, clocks) => {
                    if let Some(text) = self.0.get_mut(key) {
                        text.take_out(clocks);
                        touched.insert(*key);
                    }
                }
                NoteStep::Gone(key) => {
                    self.0.remove(key);
                    touched.insert(*key);
                }
            }
        }
        let after = touched.into_iter();
        NotesAfter(after.map(|key| (key, self.0.get(&key).cloned())).collect())
    }

    /// The memory that they take. Most have their text in common with the notes of the room.
    pub(crate) fn bytes(&self) -> usize {
        let note = |text: &Remains| 2 * size_of::<(NoteKey, Remains)>() + text.bytes();
        self.0.values().map(note).sum()
    }

    pub(crate) fn into_notes(self) -> impl Iterator<Item = (NoteKey, Remains)> {
        self.0.into_iter()
    }
}

/// What has become of each note that some steps have changed: once, and in the end.
#[derive(Debug, Default)]
pub(crate) struct NotesAfter(Vec<(NoteKey, Option<Remains>)>);

impl NotesAfter {
    /// The memory that [`NotesAfter::write_out`] takes.
    pub(crate) fn bytes(&self) -> usize {
        let note = |text: &Option<Remains>| {
            size_of::<NoteChange>() + text.as_ref().map_or(0, Remains::bytes)
        };
        self.0.iter().map(|(_, text)| note(text)).sum()
    }

    pub(crate) fn write_out(&self) -> Vec<NoteChange> {
        let change = |(key, text): &(NoteKey, Option<Remains>)| match text {
            Some(text) => NoteChange::Keep(Note {
                key: *key,
                text: text.text(),
            }),
            None => NoteChange::Forget(*key),
        };
        self.0.iter().map(change).collect()
    }

    /// The notes that are there afterwards.
    pub(crate) fn kept(&self) -> impl Iterator<Item = NoteKey> {
        let kept = self.0.iter().filter(|(_, text)| text.is_some());
        kept.map(|(key, _)| *key)
    }
}
