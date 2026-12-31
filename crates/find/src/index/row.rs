//! One page in the index.

use std::ops::Range;

use zettel_text::{TitleWord, first_letters, title_words};

use super::TitleRow;
use super::lexicon::{Lexicon, WordId};
use super::personal::Personal;
use crate::found::FoundBy;
use crate::score::{Days, Standing};
use crate::title::Title;

#[derive(Debug)]
pub(super) struct Row {
    pub(super) number: u32,
    /// The number of the row of the page it is in.
    pub(super) above: Option<u32>,
    age: Days,
    /// What the standing of the page adds to its score.
    pub(super) worth: f64,
    title: Named,
    names: Box<[Named]>,
}

/// A title, or another name of a page.
#[derive(Debug)]
pub(super) struct Named {
    pub(super) text: Box<str>,
    words: Box<[WordId]>,
    joined: Box<[(WordId, Range<u16>)]>,
    /// See [`Title::accented`].
    accented: Box<[bool]>,
    /// See [`first_letters`].
    letters: Box<str>,
}

impl Row {
    pub(super) fn new(
        row: TitleRow,
        personal: &Personal,
        intern: &mut dyn FnMut(&str) -> WordId,
    ) -> Self {
        let title = Named::new(row.title, intern);
        let names = row.names.into_iter().map(|name| Named::new(name, intern));
        Self {
            number: row.number,
            above: row.above,
            age: row.age,
            worth: personal.standing(row.number, row.age).worth(),
            title,
            names: names.collect(),
        }
    }

    /// Takes what the person has to do with the page now.
    pub(super) fn stands(&mut self, personal: &Personal) {
        self.worth = self.standing(personal).worth();
    }

    pub(super) fn standing(&self, personal: &Personal) -> Standing {
        personal.standing(self.number, self.age)
    }

    /// Everything the page is called.
    pub(super) fn called(&self) -> impl Iterator<Item = (FoundBy, &Named)> {
        let names = self.names.iter().enumerate();
        let names = names.map(|(at, name)| (FoundBy::Name(at), name));
        std::iter::once((FoundBy::Title, &self.title)).chain(names)
    }

    pub(super) fn words(&self) -> impl Iterator<Item = WordId> {
        self.called().flat_map(|(_, named)| {
            let joined = named.joined.iter().map(|(word, _)| *word);
            named.words.iter().copied().chain(joined)
        })
    }
}

impl Named {
    fn new(text: String, intern: &mut dyn FnMut(&str) -> WordId) -> Self {
        let found = title_words(&text);
        let words = found.words.iter().map(|word| intern(word.text())).collect();
        let joined = found.joined.iter().filter_map(|joined| {
            let start = u16::try_from(joined.words.start).ok()?;
            let end = u16::try_from(joined.words.end).ok()?;
            Some((intern(&joined.text), start..end))
        });
        let texts: Vec<&str> = found.words.iter().map(TitleWord::text).collect();
        Self {
            words,
            joined: joined.collect(),
            accented: found.accented(&text),
            letters: first_letters(&texts).into_boxed_str(),
            text: text.into_boxed_str(),
        }
    }

    /// Whether it may be shortened to `text`. If not, it is not.
    pub(super) fn may_be_short(&self, text: &str) -> bool {
        self.letters.contains(text)
    }

    /// The number of words.
    pub(super) fn len(&self) -> usize {
        self.words.len()
    }

    /// Passes the folded words on.
    pub(super) fn read<T>(&self, lexicon: &Lexicon, look: impl FnOnce(Title<'_>) -> T) -> T {
        let words: Vec<&str> = self.words.iter().map(|word| lexicon.word(*word)).collect();
        let joined = self.joined.iter().map(|(word, at)| {
            let at = usize::from(at.start)..usize::from(at.end);
            (lexicon.word(*word), at)
        });
        let joined: Vec<_> = joined.collect();
        look(Title {
            words: &words,
            joined: &joined,
            accented: &self.accented,
        })
    }
}
