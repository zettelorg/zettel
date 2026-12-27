//! Labels of notes, which can become tags.

use std::collections::{HashMap, HashSet};

use zettel_api::{ImportWarning, StartImport, TagCandidate, TagId, TagName};
use zettel_db::imports::ChosenTag;
use zettel_db::tags::MOST_TAGS_ON_A_PAGE;
use zettel_import::Note;

use super::tally::{Tally, count};

/// Two labels with the same key are the same tag.
fn key(label: &TagName) -> String {
    label.as_str().to_lowercase()
}

/// The labels of a note that can be tags, in their order and each once, and how many of its other attributes
/// there are.
fn labels(note: &Note) -> (Vec<TagName>, usize) {
    let mut seen = HashSet::new();
    let mut labels = Vec::new();
    let mut others = usize::try_from(note.other_attributes).unwrap_or(usize::MAX);
    for label in &note.labels {
        match TagName::try_from(label.to_string()) {
            Ok(label) if seen.insert(key(&label)) => labels.push(label),
            Ok(_again) => {}
            Err(_no_name) => others += 1,
        }
    }
    (labels, others)
}

fn most_on_a_page() -> usize {
    usize::try_from(MOST_TAGS_ON_A_PAGE).unwrap_or(usize::MAX)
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
    pub(super) fn check(note: &Note, tally: &mut Tally) {
        let (labels, _) = labels(note);
        let too_many = labels.len().saturating_sub(most_on_a_page());
        tally.add(ImportWarning::TagsLeftOut, too_many);
    }

    /// Counts those of a note.
    pub(super) fn add(&mut self, note: &Note) {
        let (labels, others) = labels(note);
        self.others += others;
        for name in labels {
            let known = self.known.entry(key(&name));
            known.or_insert(TagCandidate { name, pages: 0 }).pages += 1;
        }
    }

    /// Those that most notes have, and how many are left out.
    pub(super) fn most_used(self) -> (Vec<TagCandidate>, usize) {
        let mut labels: Vec<_> = self.known.into_values().collect();
        let by_use = |label: &TagCandidate| {
            (
                std::cmp::Reverse(label.pages),
                label.name.as_str().to_owned(),
            )
        };
        labels.sort_by_cached_key(by_use);
        let left_out = labels.len().saturating_sub(StartImport::MAX_TAGS);
        labels.truncate(StartImport::MAX_TAGS);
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
    pub(super) fn of(&self, note: &Note, tally: &mut Tally) -> Vec<TagId> {
        let mut seen = HashSet::new();
        let (labels, _) = labels(note);
        let tags = labels.iter().filter_map(|label| self.0.get(&key(label)));
        let mut tags: Vec<TagId> = tags.copied().filter(|tag| seen.insert(*tag)).collect();
        let too_many = tags.len().saturating_sub(most_on_a_page());
        tally.add(ImportWarning::TagsLeftOut, too_many);
        tags.truncate(most_on_a_page());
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

    use super::*;

    /// A note with these labels, and one with a value.
    fn note(labels: impl IntoIterator<Item = String>) -> Result<Note> {
        let note = TriliumNote::text("a00000000000", "A", "").labelled("author", "Ana");
        let note = labels
            .into_iter()
            .fold(note, |note, label| note.label(&label));
        let zip = Cursor::new(export(&[note])?);
        let export = Export::open(zip, &Limits::default())?;
        let id = NoteId::parse("a00000000000")?;
        export.tree().note(&id).cloned().context("no note")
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

    #[test]
    fn labels_that_look_the_same_are_one() -> Result<()> {
        let same = ["Café", "cafe\u{301}", "CAFÉ", " café "].map(str::to_owned);
        let too_long = "x".repeat(101);
        let mut labels = Labels::default();
        labels.add(&note(same.into_iter().chain([too_long]))?);
        // The author, and the one that no tag can be called.
        assert_eq!(labels.others, 2);
        let (tags, left_out) = labels.most_used();
        let tags: Vec<_> = tags
            .iter()
            .map(|tag| (tag.name.as_str(), tag.pages))
            .collect();
        assert_eq!((tags, left_out), (vec![("Café", 1)], 0));

        let mut labels = Labels::default();
        labels.add(&note(many(1_200))?);
        labels.add(&note(["label1100".to_owned()])?);
        let (tags, left_out) = labels.most_used();
        assert_eq!((tags.len(), left_out), (1_000, 200));
        assert_eq!((tags[0].name.as_str(), tags[0].pages), ("label1100", 2));
        Ok(())
    }
}
