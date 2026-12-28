//! What has gone from a note since its text died is what a page may still put back with it, and nothing else
//! may stand between the letters of a text.

use zettel_doc::engine::Remains;

use super::judge::{Lost, Verdict};
use super::many_tests::Game;
use super::tests::{
    added, left, left_of, named, read, rescue, type_into, typed_into, unseen, without,
};
use super::{MOST_STEPS, arrived};

/// "w5;w3;w1;" was under 11..20, and "1" was typed in front of its letter with this number, under 21, for a
/// block that was gone already. Both died unseen, and somebody has deleted "w3;" on purpose since. The
/// notes, and what an editor names: what stands in front of the "1", the "1", and what stands behind it.
fn sentence_and_letter(at: usize) -> ([Remains; 2], Vec<(u64, u64)>) {
    let sentence = without(unseen(&[(11, "w5;w3;w1;")]), &[(14, 3)]);
    let letter = Remains::new(unseen(&[(21, "1")]));
    let parts = typed_into((11, "w5;w3;w1;"), at, (21, "1"));
    ([sentence, letter], named(&parts))
}

/// A page names the sentence and the letter, and what it sends lacks a letter of the sentence that nobody has
/// deleted. The word that was deleted cannot stand for it.
#[test]
fn a_sentence_that_lacks_a_letter_nobody_deleted_is_put_back() {
    for (at, copy, left) in [
        (0, "1w;w3;w1;", "w5;w1;"),
        (9, "w5;w3;w;1", "w5;w1;"),
        // With the letter in the sentence, what stands in front of it and behind it is a text each.
        (3, "w5;1w3;w;", "w1;"),
        (3, "w;1w3;w1;", "w5;"),
    ] {
        let (notes, claims) = sentence_and_letter(at);
        let page = added(&[(23, copy)]);
        assert_eq!(left_of(&notes, &claims, &page), [left, ""], "{copy}");
    }
}

/// The word that went may be in the sentence where it stood, all of it. A letter that nobody has named is no
/// part of it, nor is half of the word, nor another word of as many letters.
#[test]
fn only_what_went_is_in_the_sentence_and_nothing_like_it() {
    // The last one has the letter in the word that went.
    for (at, copy) in [
        (9, "w5;w3;w1;1"),
        (0, "1w5;w1;"),
        (3, "w5;1w3;w1;"),
        (4, "w5;w13;w1;"),
    ] {
        let (notes, claims) = sentence_and_letter(at);
        let left = left_of(&notes, &claims, &added(&[(23, copy)]));
        assert_eq!(left, ["", ""], "{copy}");
    }
    for (at, copy) in [
        (9, "w5;w3;-w1;1"),
        (0, "1w5;w3;-w1;"),
        (0, "1w5;-w3;w1;"),
        (9, "w5;w3;w-1;1"),
        (9, "w5;w3w1;1"),
        (9, "w5;w4;w1;1"),
        (9, "w5;-;-w1;1"),
    ] {
        let (notes, claims) = sentence_and_letter(at);
        let left = left_of(&notes, &claims, &added(&[(23, copy)]));
        assert_eq!(left, ["w5;w1;", ""], "{copy}");
    }
    // It went from one sentence, and is no reason for anything in another, nor at another place of its own.
    let notes = [
        without(unseen(&[(11, "w5;w3;w1;")]), &[(14, 3)]),
        Remains::new(unseen(&[(31, "w9;w7;")])),
    ];
    let page = added(&[(50, "w5;w3;w1;"), (60, "w9;w3;w7;")]);
    let left = left_of(&notes, &[(11, 9), (31, 6)], &page);
    assert_eq!(left, ["", "w9;w7;"]);
    let page = added(&[(50, "w5;w1w3;;")]);
    assert_eq!(left_of(&notes, &[(11, 9)], &page), ["w5;w1;", "w9;w7;"]);
}

/// What a page sends of this text with one letter less, or with one more that nobody has named.
fn nearly(text: &str) -> impl Iterator<Item = String> + '_ {
    let less = (0..text.len()).map(move |at| format!("{}{}", &text[..at], &text[at + 1..]));
    let more = (0..=text.len()).map(move |at| format!("{}-{}", &text[..at], &text[at..]));
    less.chain(more)
}

/// A sentence with a letter typed into it, of which a stretch was deleted since. Then the page sends it with one
/// letter less, or with one more that nobody has named. What stands in front of the letter and what stands
/// behind it are a text each, and the letter is one. The room has seen all of them when all can stand there, and
/// what it has seen can always stand there: with nothing between the letters of a text but all of the stretch
/// that went from it.
#[test]
fn a_sentence_is_there_with_all_its_letters_and_only_what_went_between_them() {
    let sentence = "the letter e here";
    let stretches = (0..sentence.len()).flat_map(|from| (1..5).map(move |many| from..from + many));
    let stretches: Vec<_> = stretches
        .filter(|gone| gone.end <= sentence.len())
        .collect();
    let places = (0..=sentence.len()).step_by(2);
    let mut verdict = Verdict::default();
    for (at, gone) in places.flat_map(|at| stretches.iter().map(move |gone| (at, gone))) {
        let parts = typed_into((1, sentence), at, (50, "x"));
        let went = 1 + gone.start as u64..1 + gone.end as u64;
        let notes = [
            without(unseen(&[(1, sentence)]), &[(went.start, gone.len() as u64)]),
            Remains::new(unseen(&[(50, "x")])),
        ];
        let lost = parts.iter();
        let lost: Vec<_> = lost
            .filter_map(|(clock, text)| Lost::without(*clock, text, &went))
            .collect();
        for copy in nearly(&read(&parts)) {
            let notes: Vec<_> = notes.iter().collect();
            let page = added(&[(60, &copy)]);
            let (clocks, _) = arrived(&rescue(&named(&parts)), &page, &notes);
            verdict.hear(&lost, &[copy], &clocks);
        }
    }
    let Verdict { honest, other, .. } = verdict;
    assert!(honest > 2_000 && other > 5_000, "{honest} {other}");
    assert_eq!(verdict.is_right(), Ok(()));
}

/// The page has "at" once: it is the end of "cat", from which a letter has gone since. That letter is in
/// "cat" once. With two of them there, "cat" has one between its letters that nobody knows.
#[test]
fn what_went_is_the_reason_once() {
    let notes = [
        without(unseen(&[(1, "c-at")]), &[(2, 1)]),
        Remains::new(unseen(&[(10, "at")])),
    ];
    let claims = [(1, 4), (10, 2)];
    let left = |copy: &str| left_of(&notes, &claims, &added(&[(50, copy)]));
    assert_eq!(left("c-at"), ["", "at"]);
    assert_eq!(left("c-atat"), ["", ""]);
    assert_eq!(left("c--at"), ["cat", ""]);
    // What somebody has typed in two texts does not make one letter of the two.
    let notes = [
        without(unseen(&[(3, "a-b")]), &[(4, 1)]),
        Remains::new(unseen(&[(7, "cd")])),
    ];
    let page = added(&[(50, "a-b"), (60, "c-d")]);
    let left = left_of(&notes, &[(3, 3), (7, 2)], &page);
    assert_eq!(left.concat().len(), 2, "{left:?}");
}

/// Two sentences have each lost a word since, and a letter was typed into each, or two into one.
#[test]
fn two_sentences_that_have_each_lost_a_word_since_are_found() {
    let (one, two) = ((1, "one letter here"), (101, "two letter there"));
    let notes = [
        without(unseen(&[one]), &[(5, 7)]),
        without(unseen(&[two]), &[(105, 7)]),
        Remains::new(unseen(&[(50, "e")])),
        Remains::new(unseen(&[(60, "e")])),
    ];
    let with = |(clock, text): (u64, &str), typed: &[(usize, u64)]| {
        let mut parts = vec![(clock, text.to_owned())];
        for (at, clock) in typed {
            type_into(&mut parts, *at, (*clock, "e"));
        }
        parts
    };
    for (first, second, reads) in [
        (
            with(one, &[(6, 50)]),
            with(two, &[(11, 60)]),
            "two letter ethere",
        ),
        (
            with(one, &[(0, 50)]),
            with(two, &[(16, 60)]),
            "two letter theree",
        ),
        (
            with(two, &[]),
            with(one, &[(4, 50), (10, 60)]),
            "one eletteer here",
        ),
    ] {
        assert_eq!(read(&second), reads);
        let claims = [named(&first), named(&second)].concat();
        let page = [(200, read(&first)), (300, read(&second))];
        let left = left_of(&notes, &claims, &added(&page));
        assert_eq!(left.concat(), "", "{page:?}");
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
/// died: every so many letters there is one. The notes of it and of the letters, what an editor names of it, and
/// what the page puts back.
fn long_block(
    game: &mut Game,
    (letters, different): (u64, u64),
    gone_every: u64,
    letters_typed: u64,
) -> (Vec<Remains>, Vec<(u64, u64)>, String) {
    let (first, text) = typed(game, letters, different);
    let mut gone = Vec::new();
    for stretch in 0..letters / gone_every {
        let from = stretch * gone_every + game.below(gone_every - 20);
        gone.push((first + from, 1 + game.below(19)));
    }
    let mut notes = vec![without(unseen(&[(first, &text)]), &gone)];
    let mut parts = vec![(first, text)];
    for typed_before in 0..letters_typed {
        let place = usize::try_from(game.below(letters + typed_before)).unwrap();
        let (clock, letter) = typed(game, 1, different);
        type_into(&mut parts, place, (clock, &letter));
        notes.push(Remains::new(unseen(&[(clock, &letter)])));
    }
    (notes, named(&parts), read(&parts))
}

/// How many notes have something left, and how many letters were compared.
fn looked_for(notes: &[Remains], claims: &[(u64, u64)], page: &[(u64, &str)]) -> (usize, usize) {
    let all: Vec<_> = notes.iter().collect();
    let (clocks, steps) = arrived(&rescue(claims), &added(page), &all);
    let is_left = |note: &&Remains| {
        let mut note = (*note).clone();
        note.take_out(&clocks);
        !note.is_empty()
    };
    (notes.iter().filter(is_left).count(), steps)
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
            let (notes, claims, copy) = long_block(&mut game, block, gone_every, letters_typed);
            let (left, steps) = looked_for(&notes, &claims, &[(game.clock + 9, &copy)]);
            assert_eq!(left, 0, "{block:?}");
            assert!(steps <= most_steps * copy.len(), "{block:?}: {steps}");
        }
    }
}

/// A page has typed a long text of its own in the update, which is no text that it names. To see that costs
/// little, and a sentence beside it that has lost a word since is found.
#[test]
fn a_long_text_that_is_none_of_those_named_costs_little() {
    let mut game = Game {
        random: 5,
        clock: 1,
    };
    let (mut notes, mut claims, _) = long_block(&mut game, (20_000, 20), 20_000, 3);
    let (_, other) = typed(&mut game, 20_000, 20);
    notes.push(without(unseen(&[(900_001, "w5;w3;w1;")]), &[(900_004, 3)]));
    claims.push((900_001, 9));
    let page = [
        (2_000_000, other.as_str()),
        (2_100_000, "w5;w3;w1;, and more"),
    ];
    let (left, steps) = looked_for(&notes, &claims, &page);
    assert_eq!(left, 1, "of {}", notes.len());
    assert!(steps < MOST_STEPS / 16, "{steps}");
}

/// Every letter could be the beginning of every text, or of one that has gone from them.
#[test]
fn a_crafted_claim_of_texts_that_have_lost_letters_costs_little() {
    let many: Vec<_> = (0..1_000)
        .map(|at| (1 + 40 * at, "a".repeat(31) + "b"))
        .collect();
    let notes: Vec<_> = many
        .iter()
        .map(|(clock, text)| without(unseen(&[(*clock, text)]), &[(clock + 7, 1)]))
        .collect();
    let claims: Vec<_> = many.iter().map(|(clock, _)| (*clock, 32)).collect();
    // Each comparison is a step, so that the steps say how long it took: here it is millions.
    for page in ["a".repeat(100_000), ("a".repeat(29) + "-").repeat(3_000)] {
        let (left, steps) = looked_for(&notes, &claims, &[(2_000_000, &page)]);
        assert_eq!(left, 1_000);
        assert!((1 << 21..=MOST_STEPS).contains(&steps), "{steps}");
    }
}

/// Forty-one letters "a", of which every second one has gone since. Each of those reads like the letter
/// behind it, so it can be there or not. That is asked once for each place where a page can have it, and
/// not once for each way to that place.
#[test]
fn a_text_of_one_letter_that_has_lost_every_second_one_costs_little() {
    let gone: Vec<_> = (0..20).map(|at| (2 + 2 * at, 1)).collect();
    let notes = [without(unseen(&[(1, "a".repeat(41))]), &gone)];
    for copy in [41, 21, 30] {
        let page = "a".repeat(copy);
        let (left, steps) = looked_for(&notes, &[(1, 41)], &[(100, &page)]);
        assert_eq!((left, steps < 1 << 16), (0, true), "{copy}: {steps}");
    }
}

/// A page has typed on behind what it puts back, in one piece, and a second piece has a word in it that was
/// deleted since. What stands beside a text is between no letters of one.
#[test]
fn what_stands_beside_a_text_is_not_between_its_letters() {
    let hello = Remains::new(unseen(&[(1, "hello")]));
    let notes = |at: usize| {
        let ([sentence, letter], claims) = sentence_and_letter(at);
        (
            [hello.clone(), sentence, letter],
            [vec![(1, 5)], claims].concat(),
        )
    };
    for (at, page) in [
        (3, [(50, "hello, x"), (60, "w5;1w3;w1;")]),
        (3, [(50, "w5;1w3;w1;"), (60, "hello, x")]),
        (6, [(50, "- hello"), (60, "w5;w3;1w1;")]),
    ] {
        let (notes, claims) = notes(at);
        let left = left_of(&notes, &claims, &added(&page));
        assert_eq!(left.concat(), "", "{page:?}");
    }
    // In the middle of the text it is between its letters.
    let page = [(50, "hel, lo"), (60, "w5;1w3;w1;")];
    let (notes, claims) = notes(3);
    let left = left_of(&notes, &claims, &added(&page));
    assert_eq!(left, ["hello", "", ""], "{page:?}");
}

/// A page puts back a sentence with a word in it that was deleted since, and types a new word beside it, which
/// looks like a word of the sentence with a letter more: "w13;" and "w1;". The sentence needs none of it.
#[test]
fn a_new_word_that_looks_like_a_lost_one_with_a_letter_more_takes_nothing_from_the_sentence() {
    // "w6;" was under 13..16, between "w3;" and the "1" that was typed behind it.
    let sentence = [(9, "w3;"), (13, "w6;"), (12, "1"), (6, "w2;"), (2, "w1;")];
    let notes = [
        without(unseen(&sentence), &[(13, 3)]),
        Remains::new(unseen(&[(16, "1")])),
    ];
    let claims = [(2, 3), (6, 3), (9, 4), (13, 3), (16, 1)];
    for new in ["w13;", "w1-;", "-w1;", "w1;-"] {
        let page = [(16, "1"), (19, "1w3;w6;1w2;w1;"), (34, new)];
        let left = left_of(&notes, &claims, &added(&page));
        assert_eq!(left.concat(), "", "{new}");
        let page = [(16, "1"), (19, new), (34, "1w3;w6;1w2;w1;")];
        let left = left_of(&notes, &claims, &added(&page));
        assert_eq!(left.concat(), "", "{new}");
    }
}

/// A page types on behind the texts that it puts back, and types a new word that looks like one of them
/// with a letter more. Each text stands together in its writing, whatever is behind it there.
#[test]
fn what_is_typed_behind_a_text_in_its_writing_takes_nothing_from_it() {
    let notes = [
        without(unseen(&[(2, "w5;w3;w7;")]), &[(5, 3)]),
        Remains::new(unseen(&[(20, "w1;")])),
    ];
    let page = [
        (50, "w13;"),
        (60, "w1;, and more"),
        (80, "w5;w3;w7;, and more"),
    ];
    let left = left_of(&notes, &[(2, 9), (20, 3)], &added(&page));
    assert_eq!(left.concat(), "");
}

/// A note that has never had the word knows nothing of it. Named or not, it is not what may be between.
#[test]
fn a_note_that_never_had_a_word_says_nothing_of_it() {
    let texts = [unseen(&[(11, "w5;"), (17, "w1;")])];
    let page = [(50, "w5;w3;w1;")];
    assert_eq!(left(&texts, &[(11, 9)], &page), ["w5;w1;"]);
    assert_eq!(left(&texts, &[(11, 9), (30, 3)], &page), ["w5;w1;"]);
    assert_eq!(left(&texts, &[(11, 3), (17, 3)], &page), [""]);
}
