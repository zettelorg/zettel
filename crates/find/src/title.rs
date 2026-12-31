//! Matching a query with a title.

use std::ops::Range;

use zettel_text::{Pattern, WordEnd, initials, is_filler, is_symbol};

use crate::constants::ORDER_WITH_GAPS;
use crate::evidence::Proof;
use crate::quality::{Likeness, quality};
use crate::share::Share;
use crate::terms::{Alternative, Form, Term, Terms};

/// The folded words of a title, as [`zettel_text::title_words`] gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Title<'t> {
    pub words: &'t [&'t str],
    /// Compounds in one word, each with the words it is made of.
    pub joined: &'t [(&'t str, Range<usize>)],
    /// Which of the words are written with an accent, as [`zettel_text::TitleWords::accented`] gives it.
    pub accented: &'t [bool],
}

/// How well a title answers a query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TitleMatch {
    /// How well it answers each term, in the order of [`Terms::terms`].
    pub per_term: Vec<Option<Proof>>,
    /// How many of its words are part of an answer. With fewer words than there are terms, optional
    /// ones included, a title lacks something that was typed, and is not covered fully.
    pub coverage: Share,
    /// Whether the answers stand in the order of the terms.
    pub order: Share,
}

/// The best answer that a title has for a term.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Answer<'a> {
    pub(crate) proof: Proof,
    /// The words it is made of. Never empty.
    pub(crate) places: Vec<Place<'a>>,
}

/// A word of a title that is part of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place<'a> {
    pub(crate) at: usize,
    /// What was looked for there.
    pub(crate) wanted: &'a str,
}

impl TitleMatch {
    fn new(answers: &[Option<Answer<'_>>], title: Title<'_>) -> Self {
        let proof = |answer: &Option<Answer<'_>>| answer.as_ref().map(|answer| answer.proof);
        let places = || answers.iter().flatten().flat_map(|answer| &answer.places);
        let is_used = |word: usize| places().any(|place| place.at == word);
        let used = (0..title.words.len()).filter(|word| is_used(*word)).count();
        // An emoji that nobody asked for only decorates the title.
        let words = title.words.iter().enumerate();
        let counted = words.filter(|(at, word)| is_used(*at) || !is_symbol(word));
        let decorated = title
            .words
            .iter()
            .take_while(|word| is_symbol(word))
            .count();
        Self {
            per_term: answers.iter().map(proof).collect(),
            coverage: Share::of(used, counted.count().max(answers.len())),
            order: order(answers, decorated, title.words),
        }
    }
}

/// How well a title answers each term. What is excluded is not looked at.
#[must_use]
pub fn match_title(terms: &Terms, title: Title<'_>) -> TitleMatch {
    TitleMatch::new(&answers(terms, title), title)
}

/// Whether a title has what a query excludes, or any other form.
#[must_use]
pub fn has_form(form: &Form, title: Title<'_>) -> bool {
    find(form, title).is_some()
}

/// The best answer to each term.
pub(crate) fn answers<'a>(terms: &'a Terms, title: Title<'a>) -> Vec<Option<Answer<'a>>> {
    let answer = |term| answer(term, title, terms.likeness);
    terms.terms.iter().map(answer).collect()
}

fn answer<'a>(term: &'a Term, title: Title<'a>, likeness: Likeness) -> Option<Answer<'a>> {
    let mut best = term
        .typed
        .as_ref()
        .and_then(|typed| typed_word(typed, title, likeness));
    for Alternative { form, proof } in &term.alternatives {
        // The first of equal answers stays.
        if best
            .as_ref()
            .is_none_or(|best| proof.share() > best.proof.share())
            && let Some(places) = find(form, title)
        {
            best = Some(Answer {
                proof: *proof,
                places,
            });
        }
    }
    best
}

/// The word of the title that answers a typed word best.
fn typed_word<'a>(typed: &'a Pattern, title: Title<'a>, likeness: Likeness) -> Option<Answer<'a>> {
    let mut best: Option<(Proof, usize)> = None;
    for (at, word) in title.words.iter().enumerate() {
        let proof = quality(&typed.text, word, typed.end, likeness);
        let is_better = |proof: &Proof| best.is_none_or(|(best, _)| proof.share() > best.share());
        if let Some(proof) = proof.filter(is_better) {
            best = Some((proof, at));
        }
    }
    let (proof, at) = best?;
    let wanted = typed.text.as_str();
    Some(Answer {
        proof,
        places: vec![Place { at, wanted }],
    })
}

/// Where a title has `form`. Stems are left out: whether a word of a title is another form of what
/// was typed is for [`quality`] to say.
fn find<'a>(form: &'a Form, title: Title<'a>) -> Option<Vec<Place<'a>>> {
    match form {
        Form::Word(pattern) => find_word(pattern, title).or_else(|| find_joined(pattern, title)),
        Form::Stem(_) | Form::Akin(_) => None,
        Form::Initials(text) => {
            let mut runs = initials(title.words).into_iter();
            let (_, words) = runs.find(|(found, _)| found == text)?;
            let place = |at: usize| title.words.get(at).map(|wanted| Place { at, wanted });
            words.map(place).collect()
        }
        Form::Phrase(words) => (0..title.words.len()).find_map(|start| {
            let places = words
                .iter()
                .map(|word| place(&word.pattern, title, start + word.offset));
            places.collect()
        }),
        Form::All(patterns) => {
            let places = patterns.iter().map(|pattern| find_word(pattern, title));
            Some(places.collect::<Option<Vec<_>>>()?.concat())
        }
    }
}

fn find_word<'a>(pattern: &'a Pattern, title: Title<'a>) -> Option<Vec<Place<'a>>> {
    let place = (0..title.words.len()).find_map(|at| place(pattern, title, at))?;
    Some(vec![place])
}

/// The words of a compound that is `pattern` when written as one.
fn find_joined<'a>(pattern: &Pattern, title: Title<'a>) -> Option<Vec<Place<'a>>> {
    let mut joined = title.joined.iter();
    let (_, words) = joined.find(|(text, _)| is_match(pattern, text))?;
    let place = |at: usize| title.words.get(at).map(|wanted| Place { at, wanted });
    words.clone().map(place).collect()
}

fn place<'a>(pattern: &'a Pattern, title: Title<'a>, at: usize) -> Option<Place<'a>> {
    let wanted = pattern.text.as_str();
    is_match(pattern, title.words.get(at)?).then_some(Place { at, wanted })
}

fn is_match(pattern: &Pattern, word: &str) -> bool {
    match pattern.end {
        WordEnd::Whole => word == pattern.text,
        WordEnd::Open => word.starts_with(&pattern.text),
    }
}

/// All of it if the answers follow each other without a gap, some if they are only in order. Common words
/// between them are no gap: "Who waters the plants" is about watering plants.
fn order(answers: &[Option<Answer<'_>>], decorated: usize, words: &[&str]) -> Share {
    let is_next = |a: &(usize, usize), b: &(usize, usize)| {
        let between = words.get(a.1 + 1..b.0);
        between.is_some_and(|between| between.iter().all(|word| is_filler(word)))
    };
    let is_sequence = |answer: &Answer<'_>| {
        let is_next = |a: &Place<'_>, b: &Place<'_>| b.at == a.at + 1;
        answer.places.len() > 1 && answer.places.is_sorted_by(is_next)
    };
    let spans: Vec<(usize, usize)> = answers
        .iter()
        .flatten()
        .filter_map(|answer| {
            let at = answer.places.iter().map(|place| place.at);
            Some((at.clone().min()?, at.max()?))
        })
        .collect();
    let is_same = |a: &(usize, usize), b: &(usize, usize)| a == b;
    match spans.as_slice() {
        [] => Share::NONE,
        // Several words side by side in one answer are in order already.
        [_] if answers.iter().flatten().any(is_sequence) => Share::ALL,
        [(start, _)] if *start <= decorated => ORDER_WITH_GAPS,
        [_] => Share::NONE,
        spans if spans.is_sorted_by(|a, b| is_same(a, b) || is_next(a, b)) => Share::ALL,
        spans if spans.is_sorted_by(|a, b| is_same(a, b) || b.0 > a.0) => ORDER_WITH_GAPS,
        _ => Share::NONE,
    }
}

#[cfg(test)]
#[path = "title_tests.rs"]
mod tests;
