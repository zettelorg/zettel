//! The tags of a writer, and which pages have them.

use proptest::prelude::Rng;

use super::{Book, Key, Made, TagChange, WrittenTag};

impl Book {
    pub(super) fn think_of_tags(&self, kind: u32, dice: &mut impl Rng) -> Option<TagChange> {
        let known = self.tags.iter().filter(|(_, tag)| tag.id.is_some());
        let known: Vec<Key> = known.map(|(key, _)| *key).collect();
        let pages = self.pages.iter();
        let pages = pages.filter(|(_, page)| page.id.is_some() && page.trashed_with.is_none());
        // Every tag with every page that has it, or does not.
        let pairs = |has: bool| -> Vec<(Key, Key)> {
            let with_each = pages.clone().flat_map(|(key, page)| {
                let tags = known
                    .iter()
                    .filter(move |tag| page.tags.contains(*tag) == has);
                tags.map(move |tag| (*key, *tag))
            });
            with_each.collect()
        };
        let at = usize::try_from(dice.next_u32()).unwrap();
        let one = || known.get(at.checked_rem(known.len())?).copied();
        let pair = |has| {
            let pairs = pairs(has);
            pairs.get(at.checked_rem(pairs.len())?).copied()
        };
        Some(match kind {
            0 | 1 => TagChange::Make,
            2..=5 => {
                let (page, tag) = pair(false)?;
                TagChange::Put { page, tag }
            }
            6 => {
                let (page, tag) = pair(true)?;
                TagChange::TakeOff { page, tag }
            }
            7 => TagChange::Rename(one()?),
            _ => TagChange::Delete(one()?),
        })
    }

    /// `name` is for a tag that is new or gets another one.
    pub(super) fn change_tags(&mut self, change: TagChange, name: String, made: Option<Made>) {
        // The number that was next before this change.
        let key = self.next - 1;
        match change {
            TagChange::Make => {
                let id = match made {
                    Some(Made::Tag(id)) => Some(id),
                    Some(Made::Page(_) | Made::Thread(_) | Made::Assistant(_)) | None => None,
                };
                self.tags.insert(key, WrittenTag { id, name });
            }
            TagChange::Rename(tag) => {
                self.tags.entry(tag).and_modify(|tag| tag.name = name);
            }
            TagChange::Delete(tag) => {
                self.tags.remove(&tag);
                for page in self.pages.values_mut() {
                    page.tags.remove(&tag);
                }
            }
            TagChange::Put { page, tag } => {
                self.page(page).tags.insert(tag);
            }
            TagChange::TakeOff { page, tag } => {
                self.page(page).tags.remove(&tag);
            }
        }
    }
}
