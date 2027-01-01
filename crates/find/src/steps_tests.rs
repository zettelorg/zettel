use zettel_text::title_words;

use super::*;
use crate::body::{Times, strength};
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
        let times = Times {
            all: u32::from(in_text.contains(&at)),
            ..Times::default()
        };
        strength(times, Proof::FULL)
    };
    let body = BodyMatch {
        per_term: (0..step.terms.terms.len()).map(share).collect(),
        nearness: Share::NONE,
        verbatim: Share::NONE,
        words: 50,
        passage: TermSet::ALL,
    };
    let title = Title {
        words: &texts,
        joined: &[],
        accented: &[],
    };
    let judged = step.judge("", title, (Some(&body), TermSet::NONE), STANDING);
    judged.map(|judged| judged.score)
}

#[test]
fn in_the_last_step_one_known_word_is_enough_and_the_rarest_counts_most() {
    let words = Words::new(1_000, &[("wine", 90), ("goes", 200), ("goulash", 2)]);
    let step = step_of(
        Stage::SomeMissing,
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

/// "acknowlegement" in somebody's notes is on a page, so it is what was typed, however many pages have the right word.
#[test]
fn a_word_that_a_page_has_is_never_taken_for_a_mistake() {
    let words = Words::new(1_000, &[("acknowlegement", 1), ("acknowledgement", 900)]);
    let step = step_of(Stage::Typed, "acknowlegement ", &words);
    let score = judged(&step, "Notes", &[0]);
    assert_eq!(score.map(Score::certainty), Some(Certainty::Complete));
    let step = step_of(Stage::Respelled, "acknowlegement ", &words);
    assert_eq!(step.spellings().count(), 0);
}

/// A page that has only "SOP" is found by the whole words, and none of them was read as another one.
#[test]
fn an_abbreviation_is_no_spelling() {
    let known = [
        ("standard", 5),
        ("operating", 5),
        ("procedure", 5),
        ("sop", 2),
    ];
    let words = Words::new(1_000, &known);
    let spelled = |text| {
        let step = step_of(Stage::Respelled, text, &words);
        let is_sop = |form: &Form| matches!(form, Form::Word(word) if word.text == "sop");
        let mut terms = step.terms.terms.iter();
        assert!(terms.all(|term| term.alternatives.iter().any(|it| is_sop(&it.form))));
        let spellings = step
            .spellings()
            .map(|it| (it.typed.to_owned(), it.word.to_owned()));
        spellings.collect::<Vec<_>>()
    };
    assert_eq!(spelled("standard operating procedure "), []);
    let meant = ("standart".to_owned(), "standard".to_owned());
    assert_eq!(spelled("standart operating procedure "), [meant]);
}

/// A dash excludes a word, but where that leaves nothing it was a dash.
#[test]
fn an_exclusion_that_leaves_nothing_is_none() {
    let words = Words::new(1_000, &[("git", 5), ("push", 5), ("force", 5)]);
    let mut steps = Steps::new("git push -force", Typing::Finished, &words);
    let mut excluded = Vec::new();
    while let Some(step) = steps.next(0, &words) {
        excluded.push((step.stage, step.terms.excluded.len()));
    }
    assert!(excluded.contains(&(Stage::Typed, 1)));
    assert!(excluded.contains(&(Stage::SomeMissing, 0)), "{excluded:?}");
    let mut steps = Steps::new("git push -force", Typing::Finished, &words);
    while let Some(step) = steps.next(2, &words) {
        let is_title = matches!(step.stage, Stage::Title | Stage::InTitle);
        assert_eq!(step.terms.excluded.len(), usize::from(!is_title));
    }
}

/// Which words of a title have an accent is known before anybody types. Reading that of each title for each letter took most of
/// the time that a search in titles has.
#[test]
fn the_accents_of_a_title_are_not_read_again() {
    let step = step_of(Stage::Title, "resume", &Words::new(9, &[("resume", 1)]));
    let judged = |accented: &[bool]| {
        let title = Title {
            words: &["resume"],
            joined: &[],
            accented,
        };
        let judged = step.judge("resume", title, (None, TermSet::NONE), STANDING);
        judged.unwrap().whole
    };
    assert_eq!(judged(&[]), Whole::Title);
    assert_eq!(judged(&[true]), Whole::AsTyped);
}
