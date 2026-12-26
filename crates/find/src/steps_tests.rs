use zettel_text::title_words;

use super::*;
use crate::body::strength;
use crate::score::{Authorship, Days, Favourite};
use crate::share::Share;
use crate::terms::Term;
use crate::testing::Words;

const STANDING: Standing = Standing {
    age: Days::new(9.0),
    visits: None,
    favourite: Favourite::No,
    author: Authorship::Unknown,
    depth: 0,
};

fn step_of(stage: Stage, text: &str, words: &Words) -> Step {
    let mut steps = Steps::new(text, Typing::Finished, words);
    let mut all = std::iter::from_fn(|| steps.next(0, words));
    all.find(|step| step.stage == stage).expect("that step")
}

/// What the step thinks of a page with this title, and with these of the terms in its text.
fn judged(step: &Step, title: &str, in_text: &[usize]) -> Option<Score> {
    let words = title_words(title);
    let texts: Vec<_> = words.words.iter().map(|word| word.text()).collect();
    let share = |at: usize| {
        let times = usize::from(in_text.contains(&at));
        strength(times, Share::ALL)
    };
    let body = BodyMatch {
        per_term: (0..step.terms.terms.len()).map(share).collect(),
        nearness: Share::NONE,
        verbatim: Share::NONE,
        words: 50,
    };
    let title = Title {
        words: &texts,
        joined: &[],
    };
    step.judge("", title, Some(&body), STANDING)
}

#[test]
fn in_the_last_step_one_known_word_is_enough_and_the_rarest_counts_most() {
    let words = Words::new(1_000, &[("wine", 90), ("goes", 200), ("goulash", 2)]);
    let step = step_of(
        Stage::Rarest,
        "which wine goes with goulash and spatzle",
        &words,
    );
    // All of them are still asked for, so it can be said that a page is without some.
    let asked: Vec<&str> = step
        .terms
        .required()
        .filter_map(|term| Some(term.typed.as_ref()?.text.as_str()))
        .collect();
    assert_eq!(asked, ["wine", "goes", "goulash", "spatzle"]);
    let at = |word: &str| {
        let is_it = |term: &Term| term.typed.as_ref().is_some_and(|typed| typed.text == word);
        step.terms.terms.iter().position(is_it).expect("a term")
    };
    let score = |text: &[usize]| judged(&step, "Notes", text);
    assert_eq!(score(&[]), None);
    let [wine, goes, goulash] = ["wine", "goes", "goulash"].map(|word| score(&[at(word)]));
    assert!(goulash > wine && wine > goes && goes.is_some());
}

/// "acknowlegement" in somebody's notes is no better than a page with the right word.
#[test]
fn a_mistake_that_somebody_else_made_too_is_only_a_guess() {
    let certainty = |right: u32, title: &str, in_text: &[usize]| {
        let words = Words::new(1_000, &[("acknowlegement", 1), ("acknowledgement", right)]);
        let step = step_of(Stage::Typed, "acknowlegement ", &words);
        judged(&step, title, in_text).map(Score::certainty)
    };
    assert_eq!(certainty(9, "Notes", &[0]), Some(Certainty::Guessed));
    // Whoever writes it in a title means it, and so does everybody if it is hardly rarer than the other.
    assert_eq!(
        certainty(9, "Acknowlegement", &[0]),
        Some(Certainty::Complete)
    );
    assert_eq!(certainty(4, "Notes", &[0]), Some(Certainty::Complete));
}
