//! All texts of a claim are decided together, over all that an update writes.

use std::ops::Range;

use zettel_doc::engine::Remains;

use super::judge::{Lost, Verdict};
use super::many_tests::Game;
use super::tests::{added, left, left_of, named, read, rescue, unseen, without, written};
use super::{Added, MOST_PLACES, MOST_STEPS, Passage, Search, Steps, Wanted, arrived, passages_of};

/// "22" and "w2;" have died unseen, and a letter of which no note knows. The page names all of it and
/// sends "2w2", and its person types "2;" behind that. "w2;" was not sent: its ";" is theirs.
#[test]
fn a_word_of_which_a_part_was_sent_is_not_there_when_its_person_types_on() {
    let texts = [unseen(&[(4, "22"), (1, "w2;")])];
    let claims = [(1, 3), (4, 3), (7, 1)];
    assert_eq!(left(&texts, &claims, &[(10_000, "2w22;")]), ["w2;"]);
    // With the word that was not sent the page has put all of it back.
    assert_eq!(left(&texts, &claims, &[(10_000, "22w2;")]), [""]);
}

/// An editor writes a sentence with a mark in it as strings of which each stands behind the one before.
/// That is one writing, and the sentence is in it, also with the word that somebody has deleted since.
#[test]
fn a_sentence_that_is_written_in_two_strings_is_found() {
    let notes = [
        without(unseen(&[(11, "see two men")]), &[(15, 4)]),
        Remains::new(unseen(&[(30, "e")])),
    ];
    let claims = [(11, 11), (30, 1)];
    for strings in [
        &[(50, "see two "), (60, "mene")][..],
        &[(50, "se"), (60, "e two mene")],
        &[(50, "see "), (60, "two "), (70, "men"), (80, "e")],
        // The page has heard of the deletion.
        &[(50, "see m"), (60, "ene")],
    ] {
        let page = written(&[strings]);
        assert_eq!(left_of(&notes, &claims, &page), ["", ""], "{strings:?}");
    }
    // Strings that stand somewhere else each are no sentence together.
    let apart = added(&[(50, "see two "), (60, "mene")]);
    assert_eq!(left_of(&notes, &claims, &apart), ["see men", ""]);
}

/// Two sentences have each lost a stretch since, and the copy of each has letters of the other.
#[test]
fn two_sentences_whose_copies_look_like_each_other_are_both_found() {
    // ";1;;11;" without its "1;", and "w1;;11w;" without "1;;" and the "1" that was typed into it.
    let notes = [
        without(unseen(&[(1, ";1;;11;")]), &[(2, 2)]),
        without(
            unseen(&[(8, "w1;;"), (16, "1"), (12, "1w;")]),
            &[(9, 3), (16, 1)],
        ),
    ];
    // As an editor names the second one, and as one range: the note knows what stood where.
    for claims in [
        &[(1, 7), (8, 4), (16, 1), (12, 3)][..],
        &[(1, 7), (8, 7), (16, 1)],
    ] {
        for page in [
            [(10_000, ";1;;11;"), (11_000, "w1;;11w;")],
            [(10_000, "w1;;11w;"), (11_000, ";1;;11;")],
        ] {
            let left = left_of(&notes, claims, &added(&page));
            assert_eq!(left, ["", ""], "{claims:?} {page:?}");
        }
    }
}

/// A sentence of three words, with letters typed into it that went again, and a word beside it that reads
/// like its end with one letter more.
#[test]
fn a_sentence_is_found_beside_a_word_that_reads_like_its_end() {
    // "21;" "1" "1w;;" "2w12" ";", of which the "1" in the middle and "2;" at the end have gone since.
    let sentence = [(10, "21;"), (14, "1"), (6, "1w;;"), (1, "2w12"), (16, ";")];
    let notes = [
        without(unseen(&sentence), &[(4, 1), (14, 1), (16, 1)]),
        Remains::new(unseen(&[(18, "22;")])),
    ];
    let claims = [named(&sentence), vec![(18, 3)]].concat();
    for page in [
        [(10_000, "21;11w;;2w12;"), (11_000, "22;")],
        [(10_000, "22;"), (11_000, "21;11w;;2w12;")],
    ] {
        let left = left_of(&notes, &claims, &added(&page));
        assert_eq!(left, ["", ""], "{page:?}");
    }
    // Without the word beside it, that word is not in the end of the sentence.
    let page = added(&[(10_000, "21;11w;;2w12;")]);
    assert_eq!(left_of(&notes, &claims, &page), ["", "22;"]);
}

/// A claim can name clocks that nobody has typed, clocks of text that is alive, the same clocks again and
/// a range in a range. None of that makes a letter count that stands between the letters of a text.
#[test]
fn what_a_claim_names_beside_its_texts_buys_nothing() {
    let cat = [unseen(&[(1, "cat")])];
    let page = [(2_000_000, "the cow ate the grass today")];
    for beside in [
        &[][..],
        &[(900_000, 3)],
        &[(900_000, 1_000_000)],
        &[(1, 3), (1, 3), (2, 1)],
    ] {
        let claims = [&[(1, 3)], beside].concat();
        assert_eq!(left(&cat, &claims, &page), ["cat"], "{beside:?}");
    }
    let hello = [unseen(&[(10, "hello world")])];
    let claims = [(10, 11), (12, 1)];
    for copy in ["h-ello world", "h-e-l-l-o- -w-o-r-l-d", "hel"] {
        let left = left(&hello, &claims, &[(50, copy)]);
        assert_eq!(left, ["hello world"], "{copy}");
    }
    // What is named twice is one text, and is there once.
    assert_eq!(left(&hello, &claims, &[(50, "hello world")]), [""]);
}

/// A text is never read from one writing into the next, whatever clocks the two have.
#[test]
fn a_text_is_in_one_writing() {
    let text = [unseen(&[(10, "hello world")])];
    let apart = added(&[(50, "hello "), (56, "world")]);
    let notes = [Remains::new(text[0].clone())];
    assert_eq!(left_of(&notes, &[(10, 11)], &apart), ["hello world"]);
    let behind = written(&[&[(50, "hello "), (56, "world")]]);
    assert_eq!(left_of(&notes, &[(10, 11)], &behind), [""]);
    // The second writing begins with what the first one lacks.
    let two = written(&[&[(50, "hello "), (56, "w")], &[(70, "orld")]]);
    assert_eq!(left_of(&notes, &[(10, 11)], &two), ["hello world"]);
}

/// What went from a note behind the last letter of a text, or in front of its first one, stood between
/// no two of its letters. A page may put it back or not, and anything else may stand there.
#[test]
fn what_went_beside_a_text_is_no_part_of_it() {
    let notes = [without(unseen(&[(1, "w5;w3;w1;")]), &[(1, 3), (7, 3)])];
    for copy in ["w5;w3;w1;", "w3;", "w5;w3;", "-w3;-"] {
        let left = left_of(&notes, &[(1, 9)], &added(&[(50, copy)]));
        assert_eq!(left, [""], "{copy}");
    }
    let left = left_of(&notes, &[(1, 9)], &added(&[(50, "w5;w;w1;")]));
    assert_eq!(left, ["w3;"]);
    // Nor is what went between two texts of a note a part of either.
    let note = without(unseen(&[(1, "w5;w3;w1;")]), &[(4, 3)]);
    let passages = passages_of(&[&note], &[1..4, 7..10]);
    let texts = passages.iter().flat_map(Passage::texts);
    let gone: Vec<_> = texts.map(|text| text.gone.len()).collect();
    assert_eq!(gone, [0, 0]);
}

/// "abb" has lost its first "b" since, and "b" is waited for as well. A page that has heard of it writes
/// "ab" and "b", and one that has not writes "abb" and "b". Both ways are read: the stretch is there, or
/// its letter is the other text.
#[test]
fn a_stretch_that_reads_like_the_letters_behind_it_is_there_or_not() {
    let notes = [
        without(unseen(&[(1, "abb")]), &[(2, 1)]),
        Remains::new(unseen(&[(10, "b")])),
    ];
    let claims = [(1, 3), (10, 1)];
    for (copy, left) in [("abb", ["", ""]), ("abbb", ["", ""]), ("ab", ["", "b"])] {
        let page = added(&[(50, copy)]);
        assert_eq!(left_of(&notes, &claims, &page), left, "{copy}");
    }
}

/// "abdd" has lost its first "d" since, and "b" is waited for as well. The page writes "abdd" and no "b"
/// of its own. The long text can end in two ways where it begins, and stands at one place all the same:
/// the "b" in it is no text.
#[test]
fn a_text_that_can_end_in_two_ways_stands_at_one_place() {
    let notes = [
        without(unseen(&[(1, "abdd")]), &[(3, 1)]),
        Remains::new(unseen(&[(6, "b")])),
    ];
    let page = added(&[(50, "abdd")]);
    assert_eq!(left_of(&notes, &[(1, 4), (6, 1)], &page), ["", "b"]);
}

/// "ab" is waited for twice: once as one text, and once as an "a" and a "b" that were typed at different
/// times and are neighbours in their note. The page writes "ab" once, and elsewhere an "a" and a "b" with
/// something between them. As one text the neighbours have no place, so each text is looked for by
/// itself, and all of them have one.
#[test]
fn neighbours_that_were_not_written_as_one_are_found_one_by_one() {
    let notes = [
        Remains::new(unseen(&[(1, "ab")])),
        Remains::new(unseen(&[(10, "a"), (20, "b")])),
    ];
    let claims = [(1, 2), (10, 1), (20, 1)];
    let writings: [&[(u64, &str)]; 2] = [&[(50, "ab")], &[(60, "a-b")]];
    assert_eq!(left_of(&notes, &claims, &written(&writings)), ["", ""]);
}

/// The places that are weighed at once are no more than a fixed number, however many letters could
/// begin a text. Those behind them come in their turn.
#[test]
fn no_more_places_are_weighed_at_once_than_a_fixed_number() {
    let notes = [
        Remains::new(unseen(&[(1, "a")])),
        Remains::new(unseen(&[(5, "b")])),
    ];
    let notes: Vec<_> = notes.iter().collect();
    let named = rescue(&[(1, 1), (5, 1)]).sorted();
    let passages = passages_of(&notes, &named);
    let page = added(&[(50, "a".repeat(MOST_PLACES + 100) + "b")]);
    let texts = passages.iter().flat_map(Passage::texts).collect();
    let steps = Steps::of(MOST_STEPS);
    let mut search = Search::new(Added::new(&page, &named, steps), texts, Wanted::Each);
    assert_eq!(search.places().len(), MOST_PLACES);
    let (clocks, _) = arrived(&rescue(&[(1, 1), (5, 1)]), &page, &notes);
    assert_eq!(clocks, [1..2, 5..6]);
}

/// A word of these letters.
fn word(game: &mut Game, letters: &[u8]) -> (u64, String) {
    let len = 1 + game.below(4);
    // Not directly after the one before: that would be typed in one go.
    game.clock += 2;
    let clock = game.clock;
    game.clock += len;
    let letter =
        |_| char::from(letters[usize::try_from(game.below(letters.len() as u64)).unwrap()]);
    (clock, (0..len).map(letter).collect())
}

/// What a page has lost and what it sends, as a test knows it.
#[derive(Default)]
struct Page {
    notes: Vec<Remains>,
    claims: Vec<(u64, u64)>,
    lost: Vec<Lost>,
    writings: Vec<Vec<(u64, String)>>,
}

impl Page {
    /// A sentence of up to three stretches that were typed at different times. A stretch of it may have
    /// gone since. There is one note of it, or one of each stretch. The page writes it as it saw it, or half
    /// of it, in one string or in two, and its person may have typed on behind it.
    fn lose_a_sentence(&mut self, game: &mut Game, letters: &[u8]) {
        let mut parts: Vec<_> = (0..1 + game.below(3))
            .map(|_| word(game, letters))
            .collect();
        let turn = usize::try_from(game.below(parts.len() as u64)).unwrap();
        parts.rotate_left(turn);
        let gone = gone_from(game, &parts);
        let went = [(gone.start, gone.end - gone.start)];
        let whole = [parts.clone()];
        let each: Vec<_> = parts.iter().cloned().map(|part| vec![part]).collect();
        let notes = if game.below(2) == 0 {
            &whole[..]
        } else {
            &each
        };
        let notes = notes.iter().map(|parts| without(unseen(parts), &went));
        self.notes.extend(notes.filter(|note| !note.is_empty()));
        let lost = parts.iter();
        self.lost
            .extend(lost.filter_map(|(clock, text)| Lost::without(*clock, text, &gone)));
        self.claims.extend(named(&parts));
        let mut copy = read(&parts);
        if game.below(4) == 0 {
            copy.truncate(copy.len() / 2);
        }
        if game.below(4) == 0 {
            copy.push_str(&word(game, letters).1);
        }
        let cut = usize::try_from(game.below(copy.len() as u64 + 1)).unwrap();
        let strings = [copy[..cut].to_owned(), copy[cut..].to_owned()];
        let strings = strings.into_iter().filter(|string| !string.is_empty());
        let new = 10_000 + 100 * self.writings.len() as u64;
        self.writings
            .push((new..).step_by(50).zip(strings).collect());
    }

    fn random(seed: u64, letters: &[u8]) -> Self {
        let random = seed * 0x9E37_79B9;
        let mut game = Game { random, clock: 1 };
        let mut page = Self::default();
        for _ in 0..1 + game.below(3) {
            page.lose_a_sentence(&mut game, letters);
        }
        // A new word somewhere else, and clocks that nobody has typed.
        if game.below(3) == 0 {
            page.writings
                .push(vec![(20_000, word(&mut game, letters).1)]);
        }
        if game.below(3) == 0 {
            page.claims.push((900_000, 1 + game.below(9)));
        }
        page
    }

    /// What the room says has arrived.
    fn arrived(&self) -> Vec<Range<u64>> {
        let notes: Vec<_> = self.notes.iter().collect();
        let writings: Vec<_> = self.writings.iter().map(Vec::as_slice).collect();
        arrived(&rescue(&self.claims), &written(&writings), &notes).0
    }
}

/// The clocks of a stretch that has gone from these parts since, or of none.
fn gone_from(game: &mut Game, parts: &[(u64, String)]) -> Range<u64> {
    let part = usize::try_from(game.below(parts.len() as u64)).unwrap();
    let (clock, text) = &parts[part];
    if game.below(3) > 0 {
        return 0..0;
    }
    let from = game.below(text.len() as u64);
    let many = 1 + game.below(text.len() as u64 - from);
    clock + from..clock + from + many
}

/// Pages of few letters, where nearly everything reads like something else: up to three sentences, with
/// stretches that have gone since, sent whole or in part, in one string or in two, with new words beside
/// them. Whatever the room takes for arrived can stand there, all of it at once. And where all that it
/// waits for can stand there at once, it has seen all of it.
#[test]
fn what_has_arrived_can_stand_there_and_what_can_all_stand_there_has_arrived() {
    for letters in [&b"ab"[..], b"w12;", b"abcdefgh"] {
        let mut verdict = Verdict::default();
        for seed in 1..30_000 {
            let page = Page::random(seed, letters);
            let writings: Vec<_> = page.writings.iter().map(|writing| read(writing)).collect();
            verdict.hear(&page.lost, &writings, &page.arrived());
        }
        let Verdict { honest, other, .. } = verdict;
        assert!(honest > 5_000 && other > 5_000, "{honest} {other}");
        assert_eq!(verdict.is_right(), Ok(()), "{letters:?}");
    }
}
