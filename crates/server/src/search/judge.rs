//! How well a page answers a step of a search, with its title and names as the database has them now.

use zettel_db::search::Confirmed;
use zettel_find::{
    BodyMatch, Form, FoundBy, Judged, Standing, Step, Term, TermSet, Title, TitleMatch, best_name,
    match_title,
};
use zettel_text::{TitleWord, title_words};

/// Calls `ask` with the words of a title.
fn with_words<T>(name: &str, ask: impl FnOnce(Title<'_>) -> T) -> T {
    let words = title_words(name);
    let texts: Vec<&str> = words.words.iter().map(TitleWord::text).collect();
    let joined = words.joined.iter();
    let joined: Vec<_> = joined
        .map(|one| (one.text.as_str(), one.words.clone()))
        .collect();
    ask(Title {
        words: &texts,
        joined: &joined,
        accented: &words.accented(name),
    })
}

/// The title and the other names.
fn names(page: &Confirmed) -> impl Iterator<Item = (FoundBy, &str)> {
    let others = page.names().iter().enumerate();
    let others = others.map(|(at, name)| (FoundBy::Name(at), name.as_str()));
    std::iter::once((FoundBy::Title, page.title())).chain(others)
}

/// What a step says of a page by its best name. `None` if it is no result of this step.
pub(super) fn judge(
    step: &Step,
    page: &Confirmed,
    (body, above): (Option<&BodyMatch>, TermSet),
    standing: Standing,
) -> Option<(Judged, FoundBy)> {
    best_name(names(page).filter_map(|(by, name)| {
        let score = with_words(name, |title| {
            step.judge(name, title, (body, above), standing)
        });
        Some((score?, by))
    }))
}

/// What a step asks for and the page has neither in a name nor in its text, and no page above it in its title.
pub(super) fn missing(
    step: &Step,
    page: &Confirmed,
    (body, above): (Option<&BodyMatch>, TermSet),
) -> Vec<String> {
    let titles: Vec<TitleMatch> = names(page)
        .map(|(_, name)| with_words(name, |title| match_title(&step.terms, title)))
        .collect();
    let in_body = body.map(|body| &body.per_term);
    let is_there = |at: usize| {
        let mut answers = titles.iter().map(|title| &title.per_term).chain(in_body);
        above.has(at)
            || answers.any(|proofs| {
                let proof = proofs.get(at).copied().flatten();
                proof.is_some_and(|proof| proof.evidence().is_there())
            })
    };
    let terms = step.terms.terms.iter().enumerate();
    terms
        .filter(|(at, term)| term.is_required() && !is_there(*at))
        .map(|(_, term)| as_text(term))
        .collect()
}

/// A term in words.
pub(super) fn as_text(term: &Term) -> String {
    if let Some(typed) = &term.typed {
        return typed.text.clone();
    }
    let form = term.alternatives.first().map(|first| &first.form);
    form.map(words_of).unwrap_or_default().join(" ")
}

pub(super) fn words_of(form: &Form) -> Vec<&str> {
    match form {
        Form::Word(word) => vec![&word.text],
        Form::Stem(stem) => vec![stem],
        Form::Akin(word) | Form::Initials(word) => vec![word],
        Form::Phrase(words) => words.iter().map(|it| it.pattern.text.as_str()).collect(),
        Form::All(words) => words.iter().map(|it| it.text.as_str()).collect(),
    }
}
