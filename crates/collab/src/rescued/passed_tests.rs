//! What may be passed over, and what may not: the letters that a browser names and of which there is no note
//! any more are a number, and no more letters than that are of no text.

use zettel_doc::engine::UnseenText;

use super::tests::{Game, added, left, unseen};
use super::{MOST_STEPS, arrived};
use crate::frames::Rescue;

/// "w5;w3;w1;" was under 11..20, and "1" was typed into it under 21. Both died unseen, and somebody has deleted
/// "w3;" on purpose since: of that word there is no note any more.
fn sentence_and_letter() -> ([UnseenText; 2], [(u64, u64); 2]) {
    let texts = [unseen(&[(11, "w5;"), (17, "w1;")]), unseen(&[(21, "1")])];
    (texts, [(11, 9), (21, 1)])
}

/// A page names the sentence and the letter, and what it sends lacks a letter of the sentence that nobody has
/// deleted. The word that was deleted cannot stand for it.
#[test]
fn a_sentence_that_lacks_a_letter_nobody_deleted_is_put_back() {
    let (texts, claims) = sentence_and_letter();
    for copy in ["1w;w3;w1;", "w5;w3;w;1", "w5;1w3;w;", "w;1w3;w1;"] {
        let left = left(&texts, &claims, &[(23, copy)]);
        assert_eq!(left, ["w5;w1;", ""], "{copy}");
    }
}

/// Three letters were named without a note. A fourth in the sentence is one that nobody has named.
#[test]
fn no_more_letters_are_passed_over_than_were_named_without_a_note() {
    let (texts, claims) = sentence_and_letter();
    for copy in ["w5;w3;-w1;1", "w5;1w3;-w1;", "1w5;-w3;w1;", "w5;w3;w-1;1"] {
        let left = left(&texts, &claims, &[(23, copy)]);
        assert_eq!(left, ["w5;w1;", ""], "{copy}");
    }
    // Two sentences have three letters each that are of no text, and three were named: they count once.
    let texts = [
        unseen(&[(11, "w5;"), (17, "w1;")]),
        unseen(&[(31, "w9;w7;")]),
    ];
    let page = [(50, "w5;w3;w1;"), (60, "w9;w8;w7;")];
    let left = left(&texts, &[(11, 9), (31, 6)], &page);
    assert_eq!(left.concat().len(), 6, "{left:?}");
}

/// How few letters are between those of a text in what a page has inserted, if all of them are there in their
/// order. One letter is somebody else's text, and counts for nothing.
fn fewest_between(text: &[char], copy: &[char], other: char) -> Option<usize> {
    let starts = copy
        .iter()
        .enumerate()
        .filter(|(_, letter)| text.first() == Some(*letter));
    let between = starts.filter_map(|(start, _)| {
        let mut wanted = text.iter().peekable();
        let mut between = 0;
        for letter in copy.get(start..)? {
            if wanted.next_if_eq(&letter).is_none() && *letter != other {
                between += 1;
            }
            if wanted.peek().is_none() {
                return Some(between);
            }
        }
        None
    });
    between.min()
}

/// What a page sends of this text with one letter less, or with one more that nobody has named.
fn nearly(text: &str) -> impl Iterator<Item = String> + '_ {
    let less = (0..text.len()).map(move |at| format!("{}{}", &text[..at], &text[at + 1..]));
    let more = (0..=text.len()).map(move |at| format!("{}-{}", &text[..at], &text[at..]));
    less.chain(more)
}

/// A sentence with a letter typed into it, of which a stretch was deleted since. Then the page sends it with one
/// letter less, or with one more that nobody has named. Whenever that leaves too few letters of the sentence, or
/// more between them than were deleted, the sentence is not there.
#[test]
fn a_sentence_is_only_there_with_all_its_letters_and_no_more_between_them_than_were_deleted() {
    let sentence = "the letter e here";
    let stretches = (0..sentence.len()).flat_map(|from| (1..5).map(move |many| from..from + many));
    let stretches: Vec<_> = stretches
        .filter(|gone| gone.end <= sentence.len())
        .collect();
    let (mut missing, mut wrong) = (0, Vec::new());
    for (at, gone) in (0..=sentence.len())
        .step_by(2)
        .flat_map(|at| stretches.iter().map(move |gone| (at, gone)))
    {
        let typed = format!("{}x{}", &sentence[..at], &sentence[at..]);
        let before = (1, &sentence[..gone.start]);
        let after = (1 + gone.end as u64, &sentence[gone.end..]);
        let texts = [unseen(&[before, after]), unseen(&[(50, "x")])];
        let claims = [(1, sentence.len() as u64), (50, 1)];
        let lost = format!("{}{}", before.1, after.1);
        let letters: Vec<char> = lost.chars().collect();
        for copy in nearly(&typed) {
            let page: Vec<char> = copy.chars().collect();
            let between = fewest_between(&letters, &page, 'x');
            if between.is_none_or(|between| between > gone.len()) {
                missing += 1;
                let left = left(&texts, &claims, &[(60, &copy)]);
                wrong.extend((left.first() != Some(&lost)).then(|| (copy, gone.clone())));
            }
        }
    }
    assert!(missing > 5_000, "{missing}");
    assert_eq!(wrong.len(), 0, "{:?}", &wrong[..wrong.len().min(12)]);
}

/// Of the letters that may be passed over, as few are as it takes. The page has "at" once: with one letter passed
/// over it is the end of "cat", and all but that letter is a text that was named. With two it would be "at"
/// alone, and "cat" a text of which only letters are left.
#[test]
fn as_few_letters_are_passed_over_as_it_takes() {
    let texts = [unseen(&[(1, "cat")]), unseen(&[(10, "at")])];
    let claims = [(1, 3), (10, 2), (30, 2)];
    assert_eq!(left(&texts, &claims, &[(50, "c-at")]), ["", "at"]);
    assert_eq!(left(&texts, &claims, &[(50, "c-atat")]), ["", ""]);
    assert_eq!(left(&texts, &claims, &[(50, "c--at")]), ["", "at"]);
}

/// Two sentences have each lost a word since, and a letter was typed into each. There are as many letters to pass
/// over as the two words have: one more in the first sentence would be one too few for the second.
#[test]
fn two_sentences_that_have_each_lost_a_word_since_are_found() {
    let texts = [
        unseen(&[(1, "one "), (12, "here")]),
        unseen(&[(101, "two "), (112, "there")]),
        unseen(&[(50, "e")]),
        unseen(&[(60, "e")]),
    ];
    let claims = [(1, 15), (101, 16), (50, 1), (60, 1)];
    for page in [
        [(200, "one leetter here"), (300, "two letter ethere")],
        [(200, "eone letter here"), (300, "two letter theree")],
        [(200, "two letter there"), (300, "one eletteer here")],
    ] {
        assert_eq!(left(&texts, &claims, &page).concat(), "", "{page:?}");
    }
}

/// What somebody types, of so many different letters.
fn typed(game: &mut Game, letters: u64, different: u64) -> (u64, String) {
    let clock = game.clock;
    game.clock += letters;
    let letter = |_| char::from(b'a' + u8::try_from(game.below(different)).unwrap());
    (clock, (0..letters).map(letter).collect())
}

/// A long block by one person, who then typed letters into it. Stretches of it were deleted on purpose after it
/// died: every so many letters there is one. What is left of it and the letters, what names all of it, and what
/// the page puts back.
fn long_block(
    game: &mut Game,
    (letters, different): (u64, u64),
    gone_every: u64,
    letters_typed: u64,
) -> (Vec<UnseenText>, Vec<(u64, u64)>, String) {
    let (first, text) = typed(game, letters, different);
    let (mut runs, mut at) = (Vec::new(), 0);
    for stretch in 0..letters / gone_every {
        let from = stretch * gone_every + game.below(gone_every - 20);
        let from = usize::try_from(from).unwrap();
        runs.push((first + at as u64, &text[at..from]));
        at = from + 1 + usize::try_from(game.below(19)).unwrap();
    }
    runs.push((first + at as u64, &text[at..]));
    let mut texts = vec![unseen(&runs)];
    let mut claims = vec![(first, letters)];
    let mut copy = text.clone();
    for _ in 0..letters_typed {
        let place = usize::try_from(game.below(copy.len() as u64)).unwrap();
        let (clock, letter) = typed(game, 1, different);
        copy.insert_str(place, &letter);
        texts.push(unseen(&[(clock, &letter)]));
        claims.push((clock, 1));
    }
    (texts, claims, copy)
}

/// How many texts are not there, and how many letters were compared.
fn looked_for(texts: &[UnseenText], claims: &[(u64, u64)], page: &[(u64, &str)]) -> (usize, usize) {
    let claims = claims.iter().map(|(clock, length)| *clock..clock + length);
    let rescue = Rescue::new(claims.collect()).unwrap();
    let (clocks, steps) = arrived(&rescue, &added(page), texts);
    let is_left = |text: &&UnseenText| {
        let mut text = (*text).clone();
        text.take_out(&clocks);
        !text.text.is_empty()
    };
    (texts.iter().filter(is_left).count(), steps)
}

/// A long block that has lost many stretches since, with letters typed into it. To read it costs a few steps for
/// each letter. Of two letters only, nearly everything looks like something else: that costs more, and is found.
#[test]
fn a_long_block_that_has_lost_many_stretches_since_costs_little() {
    for (letters, gone_every, letters_typed) in
        [(10_000, 200, 5), (10_000, 50, 20), (50_000, 250, 5)]
    {
        for (different, most_steps) in [(20, 32), (2, 1_024)] {
            let mut game = Game {
                random: 11,
                clock: 1,
            };
            let block = (letters, different);
            let (texts, claims, copy) = long_block(&mut game, block, gone_every, letters_typed);
            let (left, steps) = looked_for(&texts, &claims, &[(game.clock + 9, &copy)]);
            assert_eq!(left, 0, "{block:?}");
            assert!(steps <= most_steps * copy.len(), "{block:?}: {steps}");
        }
    }
}

/// A page has typed a long text of its own in the update, and has named a million letters of which there is no
/// note. That text is not read as letters of no text, whatever is tried. A sentence beside it, which is found
/// only with letters in between, is found afterwards: half of the steps were kept for that.
#[test]
fn what_cannot_be_read_leaves_steps_for_what_is_looked_for_apart() {
    let mut game = Game {
        random: 5,
        clock: 1,
    };
    let (mut texts, mut claims, _) = long_block(&mut game, (20_000, 20), 20_000, 3);
    let (_, other) = typed(&mut game, 20_000, 20);
    // It has lost a word since, and the page has typed on behind it.
    texts.push(unseen(&[(900_001, "w5;"), (900_007, "w1;")]));
    claims.push((900_001, 1_000_000));
    let page = [
        (2_000_000, other.as_str()),
        (2_100_000, "w5;w3;w1;, and more"),
    ];
    let (left, steps) = looked_for(&texts, &claims, &page);
    assert_eq!(left, 1, "of {}", texts.len());
    assert!(steps > MOST_STEPS / 2, "{steps}");
}

/// Every letter could be the beginning of every text, or be passed over.
#[test]
fn a_crafted_claim_with_letters_to_pass_over_costs_little() {
    let many: Vec<_> = (0..1_000)
        .map(|at| (1 + 40 * at, "a".repeat(30) + "b"))
        .collect();
    let texts: Vec<_> = many
        .iter()
        .map(|(clock, text)| unseen(&[(*clock, text)]))
        .collect();
    let mut claims: Vec<_> = many.iter().map(|(clock, _)| (*clock, 31)).collect();
    claims.push((900_000, 1_000_000));
    for page in ["a".repeat(100_000), ("a".repeat(29) + "-").repeat(3_000)] {
        let (left, steps) = looked_for(&texts, &claims, &[(2_000_000, &page)]);
        assert_eq!(left, 1_000);
        assert!((1 << 20..=MOST_STEPS).contains(&steps), "{steps}");
    }
}

/// A page has typed on behind what it puts back, in one piece, and a second piece has a word in it that was
/// deleted since. What stands behind a text is between no letters of one: it takes nothing of what may be
/// passed over in the second piece.
#[test]
fn what_stands_beside_a_text_is_not_between_its_letters() {
    let texts = [
        unseen(&[(1, "hello")]),
        unseen(&[(11, "w5;"), (17, "w1;")]),
        unseen(&[(21, "1")]),
    ];
    let claims = [(1, 5), (11, 9), (21, 1)];
    for page in [
        [(50, "hello, x"), (60, "w5;1w3;w1;")],
        [(50, "w5;1w3;w1;"), (60, "hello, x")],
        [(50, "- hello"), (60, "w5;w3;1w1;")],
    ] {
        assert_eq!(left(&texts, &claims, &page).concat(), "", "{page:?}");
    }
    // In the middle of the text it is between its letters.
    let page = [(50, "hel, lo"), (60, "w5;1w3;w1;")];
    assert_ne!(left(&texts, &claims, &page).concat(), "", "{page:?}");
}

/// A page puts back a sentence with a word in it that was deleted since, and types a new word in front of it,
/// which looks like a word of the sentence with a letter more: "w13;" and "w1;". Read as that word, it would
/// take one of the three letters that the sentence needs between its own.
#[test]
fn a_new_word_that_looks_like_a_lost_one_with_a_letter_more_takes_nothing_from_the_sentence() {
    let texts = [
        unseen(&[(9, "w3;"), (12, "1"), (6, "w2;"), (2, "w1;")]),
        unseen(&[(16, "1")]),
    ];
    // "w6;" was under 13..16.
    let claims = [(2, 3), (6, 3), (9, 4), (13, 3), (16, 1)];
    for new in ["w13;", "w1-;", "-w1;", "w1;-"] {
        let page = [(16, "1"), (19, "1w3;w6;1w2;w1;"), (34, new)];
        assert_eq!(left(&texts, &claims, &page).concat(), "", "{new}");
        let page = [(16, "1"), (19, new), (34, "1w3;w6;1w2;w1;")];
        assert_eq!(left(&texts, &claims, &page).concat(), "", "{new}");
    }
}
