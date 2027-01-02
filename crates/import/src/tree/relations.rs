//! The relations between the notes on relation maps.
//!
//! A map says only which notes are on it. How they belong together is among the attributes of these notes, of which a
//! collection can have a million. So those of the notes on a map alone are kept, from a second look at the metadata.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;

use super::json::{Fields, each_item};
use super::stream::{self, Broken, Go};
use super::{NoteId, NoteIndex, NoteTree};
use crate::text::cut;

/// How much memory all of them may take. That is some hundred thousand relations.
const MOST_BYTES: usize = 8 << 20;

/// What a relation takes with its place in a list that grows, and a name beside its letters.
const PER_RELATION: usize = 2 * size_of::<Relation>();
const PER_NAME: usize = 64;

/// Longest name that is kept, in characters.
const MOST_NAME_CHARS: usize = 100;

/// Trilium makes these itself of what stands in a note, and does not draw them: everything on a map would lead everywhere.
const UNDRAWN: [&str; 4] = [
    "imageLink",
    "includeNoteLink",
    "internalLink",
    "relationMapLink",
];

/// One note says of another one what that is to it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Relation {
    /// The places of both among the notes of the tree.
    pub(crate) from: usize,
    pub(crate) name: Arc<str>,
    pub(crate) to: usize,
}

/// Those between the notes that are on any map.
#[derive(Debug, Default)]
pub(crate) struct Relations {
    /// Sorted, and each once.
    all: Vec<Relation>,
    /// There were more than are kept, so nothing can be said of any map.
    is_cut: bool,
    held_bytes: usize,
}

impl Relations {
    /// For an export with so many notes on its maps that nobody could draw them.
    pub(crate) fn too_many() -> Self {
        Self {
            is_cut: true,
            ..Self::default()
        }
    }

    /// The relations of the note at this place to others that are on a map. `None` if some could be missing.
    pub(crate) fn of(&self, note: NoteIndex) -> Option<&[Relation]> {
        if self.is_cut {
            return None;
        }
        let place = note.get();
        let begin = self.all.partition_point(|it| it.from < place);
        let end = self.all.partition_point(|it| it.from <= place);
        self.all.get(begin..end)
    }

    pub(crate) fn held_bytes(&self) -> usize {
        self.held_bytes
    }
}

/// Reads the relations of these notes to each other.
pub(super) fn read(
    from: &mut dyn Read,
    tree: &NoteTree,
    notes: &HashSet<NoteIndex>,
) -> Result<Relations, Broken> {
    let entries = notes.iter().filter_map(|note| {
        let entry = usize::try_from(tree.note_at(*note)?.entry).ok()?;
        Some((entry, *note))
    });
    let mut wanted: HashMap<usize, NoteIndex> = entries.collect();
    let mut names: HashSet<Arc<str>> = HashSet::new();
    let mut found = Relations::default();
    if wanted.is_empty() {
        return Ok(found);
    }
    stream::read(from, usize::MAX, &mut |entry| {
        if let Some(note) = wanted.remove(&entry.number) {
            each_relation(&entry.json, |name, to| {
                let to = tree.index(&to).filter(|to| notes.contains(to));
                let Some(to) = to.filter(|_| !found.is_cut) else {
                    return;
                };
                let name = names.get(name).cloned().unwrap_or_else(|| {
                    found.held_bytes += PER_NAME + name.len();
                    let name: Arc<str> = name.into();
                    names.insert(Arc::clone(&name));
                    name
                });
                found.held_bytes += PER_RELATION;
                found.is_cut = found.held_bytes > MOST_BYTES;
                found.all.push(Relation {
                    from: note.get(),
                    name,
                    to: to.get(),
                });
            });
        }
        Ok(match wanted.is_empty() || found.is_cut {
            true => Go::Stop,
            false => Go::On,
        })
    })?;
    if found.is_cut {
        return Ok(Relations::too_many());
    }
    found.all.sort_unstable();
    found.all.dedup();
    Ok(found)
}

/// Hands over each relation in the metadata of a note that Trilium would draw: its name, and where it leads.
fn each_relation(entry: &str, mut take: impl FnMut(&str, NoteId)) {
    let Some(fields) = Fields::read(entry, &["attributes"]) else {
        return;
    };
    let Some(attributes) = fields.get("attributes") else {
        return;
    };
    // What is malformed in the list was told of when it was read first.
    let _walked = each_item::<()>(attributes, |item| {
        let read = Fields::read(item.get(), &["type", "name", "value"]);
        let read = read.filter(|it| it.text("type").as_deref() == Some("relation"));
        let Some((name, to)) = read.and_then(|it| Some((it.text("name")?, it.text("value")?)))
        else {
            return Ok(());
        };
        if let Ok(to) = NoteId::parse(&to)
            && !UNDRAWN.contains(&name.as_str())
        {
            take(cut(&name, MOST_NAME_CHARS).unwrap_or(&name), to);
        }
        Ok(())
    });
}
