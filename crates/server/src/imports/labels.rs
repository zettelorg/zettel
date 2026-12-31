//! Labels of notes, or the tags that pages had somewhere else. They can become tags.

use std::collections::{HashMap, HashSet};

use zettel_api::{
    BlockColor, ImportWarning, MOST_TAGS_ON_A_PAGE, StartImport, Tag, TagCandidate, TagId, TagName,
};
use zettel_db::imports::ChosenTag;

use super::tally::{Tally, count};

/// Two labels with the same key are the same tag.
fn key(label: &TagName) -> String {
    label.as_str().to_lowercase()
}

/// What a note is labelled with.
#[derive(Debug, Clone, Default)]
pub(super) struct Labelled {
    /// What can be tags, in their order, each with the colour that it has had: no two with one key.
    names: Vec<(TagName, Option<BlockColor>)>,
    keys: HashSet<String>,
    /// How many of them are not looked at.
    cut: usize,
    /// How many other attributes there are.
    pub(super) others: usize,
}

impl Labelled {
    /// As many as a workspace can have tags. Nobody has put more on a note, and whoever writes a file by hand could.
    const MOST: usize = StartImport::MAX_TAGS;

    /// Adds what is not there yet.
    pub(super) fn add(&mut self, name: TagName, color: Option<BlockColor>) {
        let key = key(&name);
        if self.keys.contains(&key) {
            return;
        }
        if self.names.len() >= Self::MOST {
            self.cut += 1;
            return;
        }
        self.keys.insert(key);
        self.names.push((name, color));
    }

    /// Counts tags that nobody can have.
    pub(super) fn leave_out(&mut self, tags: usize) {
        self.cut += tags;
    }
}

/// How many notes have each label.
#[derive(Debug, Default)]
pub(super) struct Labels {
    known: HashMap<String, TagCandidate>,
    /// What cannot be a tag, and is only kept.
    pub(super) others: usize,
}

impl Labels {
    /// Warns if a note has more than a page can have.
    pub(super) fn check(note: &Labelled, tally: &mut Tally) {
        let too_many = note.names.len().saturating_sub(MOST_TAGS_ON_A_PAGE);
        tally.add(ImportWarning::TagsLeftOut, too_many + note.cut);
    }

    /// Counts those of a note.
    pub(super) fn add(&mut self, note: &Labelled) {
        self.others += note.others;
        for (name, color) in &note.names {
            let known = self.known.entry(key(name));
            let new = || TagCandidate {
                name: name.clone(),
                pages: 0,
                color: *color,
            };
            known.or_insert_with(new).pages += 1;
        }
    }

    /// Offers a tag, also if no page has it.
    pub(super) fn offer(&mut self, tag: &Tag) {
        let known = self.known.entry(key(&tag.name));
        known.or_insert_with(|| TagCandidate {
            name: tag.name.clone(),
            pages: 0,
            color: Some(tag.color),
        });
    }

    /// Those that most notes have, at most so many, and how many are left out.
    pub(super) fn most_used(self, most: usize) -> (Vec<TagCandidate>, usize) {
        let mut labels: Vec<_> = self.known.into_values().collect();
        let by_use = |label: &TagCandidate| {
            (
                std::cmp::Reverse(label.pages),
                label.name.as_str().to_owned(),
            )
        };
        labels.sort_by_cached_key(by_use);
        let left_out = labels.len().saturating_sub(most);
        labels.truncate(most);
        (labels, left_out)
    }
}

/// The tags that somebody has chosen.
#[derive(Debug, Default)]
pub(super) struct Tags(HashMap<String, TagId>);

impl Tags {
    pub(super) fn new(chosen: &[ChosenTag]) -> Self {
        let chosen = chosen.iter();
        Self(
            chosen
                .map(|chosen| (key(&chosen.label), chosen.tag))
                .collect(),
        )
    }

    /// Those of a note: the first that a page can have.
    pub(super) fn of(&self, note: &Labelled, tally: &mut Tally) -> Vec<TagId> {
        let mut seen = HashSet::new();
        let names = note.names.iter();
        let tags = names.filter_map(|(label, _)| self.0.get(&key(label)));
        let mut tags: Vec<TagId> = tags.copied().filter(|tag| seen.insert(*tag)).collect();
        let too_many = tags.len().saturating_sub(MOST_TAGS_ON_A_PAGE);
        tally.add(ImportWarning::TagsLeftOut, too_many + note.cut);
        tags.truncate(MOST_TAGS_ON_A_PAGE);
        tags
    }
}

/// As a report has it.
pub(super) fn kept(others: usize, left_out: usize) -> u32 {
    count(others.saturating_add(left_out))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use anyhow::{Context as _, Result};
    use zettel_import::{Export, Limits, NoteId};
    use zettel_test_support::trilium::{TriliumNote, export};

    use super::super::trilium::labelled;
    use super::*;

    /// A note with these labels, and one with a value.
    fn note(labels: impl IntoIterator<Item = String>) -> Result<Labelled> {
        let note = TriliumNote::text("a00000000000", "A", "").labelled("author", "Ana");
        let note = labels
            .into_iter()
            .fold(note, |note, label| note.label(&label));
        let zip = Cursor::new(export(&[note])?);
        let export = Export::open(zip, &Limits::default())?;
        let id = NoteId::parse("a00000000000")?;
        let note = export.tree().note(&id).context("no note")?;
        Ok(labelled(note))
    }

    fn many(count: usize) -> impl Iterator<Item = String> {
        (0..count).map(|number| format!("label{number}"))
    }

    fn left_out(count: usize) -> Tally {
        let mut tally = Tally::default();
        tally.add(ImportWarning::TagsLeftOut, count);
        tally
    }

    #[test]
    fn a_page_gets_the_first_hundred_of_its_tags() -> Result<()> {
        let chosen = many(150).map(|label| {
            let label = TagName::try_from(label)?;
            let tag = TagId::generate();
            anyhow::Ok(ChosenTag { label, tag })
        });
        let chosen: Vec<_> = chosen.collect::<Result<_>>()?;
        let tags = Tags::new(&chosen);
        for (count, given) in [(100, 100), (130, 100)] {
            let mut tally = Tally::default();
            let found = tags.of(&note(many(count))?, &mut tally);
            let first = chosen.iter().take(given).map(|chosen| chosen.tag);
            assert_eq!(found, first.collect::<Vec<_>>());
            assert_eq!(tally, left_out(count - given));
            // The report has said the same.
            let mut tally = Tally::default();
            Labels::check(&note(many(count))?, &mut tally);
            assert_eq!(tally, left_out(count - given));
        }
        // Only those that somebody has chosen count.
        let few = Tags::new(&chosen[..3]);
        let mut tally = Tally::default();
        assert_eq!(few.of(&note(many(130))?, &mut tally).len(), 3);
        assert_eq!(tally, Tally::default());
        Ok(())
    }

    /// Whoever writes a file by hand can put any number on a page: the time is in proportion to it, and the report says it.
    #[test]
    fn more_labels_than_a_workspace_can_have_are_cut_and_counted() -> Result<()> {
        let begun = std::time::Instant::now();
        let mut labelled = Labelled::default();
        for number in 0..300_000 {
            labelled.add(TagName::try_from(format!("label{number}"))?, None);
        }
        labelled.leave_out(2);
        assert_eq!(labelled.names.len(), StartImport::MAX_TAGS);
        let mut tally = Tally::default();
        Labels::check(&labelled, &mut tally);
        assert_eq!(tally, left_out(300_002 - MOST_TAGS_ON_A_PAGE));
        // Each compared with each would be a quarter of an hour.
        assert!(begun.elapsed() < std::time::Duration::from_secs(60));
        Ok(())
    }

    #[test]
    fn labels_that_look_the_same_are_one() -> Result<()> {
        let same = ["Café", "cafe\u{301}", "CAFÉ", " café "].map(str::to_owned);
        let too_long = "x".repeat(101);
        let mut labels = Labels::default();
        labels.add(&note(same.into_iter().chain([too_long]))?);
        // The author, and the one that no tag can be called.
        assert_eq!(labels.others, 2);
        let (tags, left_out) = labels.most_used(1_000);
        let tags: Vec<_> = tags
            .iter()
            .map(|tag| (tag.name.as_str(), tag.pages))
            .collect();
        assert_eq!((tags, left_out), (vec![("Café", 1)], 0));

        let mut labels = Labels::default();
        labels.add(&note(many(1_200))?);
        labels.add(&note(["label1100".to_owned()])?);
        let (tags, left_out) = labels.most_used(1_000);
        assert_eq!((tags.len(), left_out), (1_000, 200));
        assert_eq!((tags[0].name.as_str(), tags[0].pages), ("label1100", 2));
        Ok(())
    }
}
