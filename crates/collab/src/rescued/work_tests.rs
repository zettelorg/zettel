//! The work of a claim: no letter is compared that was not paid for, and what is done for each text or
//! each shape does not grow with the update.

use zettel_doc::engine::Remains;

use super::tests::{added, left, rescue, unseen, without};
use super::{MOST_PLACES, MOST_STEPS, TextNo, searched};

/// What a claim made the room do.
#[derive(Debug)]
struct Work {
    /// The letters that were handed out to be compared.
    read: usize,
    steps: usize,
    /// How many texts were waited for, and how many of them were found.
    texts: usize,
    found: usize,
}

fn work(claims: &[(u64, u64)], page: &[(u64, String)], notes: &[Remains]) -> Work {
    let notes: Vec<&Remains> = notes.iter().collect();
    searched(&rescue(claims), &added(page), &notes, |search, passages| {
        // Neighbours that were found as one text are each of their texts.
        let is_as_one = search.texts.len() == passages.len();
        let texts = |text: &TextNo| match passages.get(text.0) {
            Some(passage) if is_as_one => passage.texts().len(),
            _ => 1,
        };
        Work {
            read: search.added.compared(),
            steps: search.added.steps.used(),
            texts: passages.iter().map(|passage| passage.texts().len()).sum(),
            found: search.found.iter().map(texts).sum(),
        }
    })
}

/// One long string comes for a block that is gone, in the update that names it, and letters were typed
/// into it here and there. Each of them cuts the string: the one named range is a thousand texts, and
/// the last clock of each is somewhere in the long string. Where the letters begin that are later is
/// looked up for each, and the string is not read once more for that: what is read is what the steps
/// pay for, and that is a few times the update and not a thousand times.
#[test]
fn a_long_string_is_not_read_once_for_each_text_that_it_is_cut_into() {
    let (first, len, many) = (1_000_u64, 200_000_usize, 1_000_usize);
    let string = "a".repeat(len);
    let piece = len / (many + 1);
    let mut reads: Vec<(u64, String)> = Vec::new();
    let mut writes = vec![(first, string.clone())];
    for at in 0..many {
        let (from, to) = (at * piece, (at + 1) * piece);
        reads.push((first + from as u64, string[from..to].to_owned()));
        let typed = (first + (len + at) as u64, "x".to_owned());
        reads.push(typed.clone());
        writes.push(typed);
    }
    reads.push((
        first + (many * piece) as u64,
        string[many * piece..].to_owned(),
    ));
    let note = Remains::new(unseen(&reads));
    let work = work(&[(first, len as u64)], &writes, &[note]);
    assert_eq!((work.texts, work.found), (many + 1, 0), "{work:?}");
    assert!(
        work.read <= work.steps && work.steps <= MOST_STEPS,
        "{work:?}"
    );
    assert!(work.read <= 2 * (len + many), "{work:?}");
}

/// A thousand texts begin with the same letter, and none of them can stand anywhere: the page is older
/// than they are. Each is looked at wherever that letter stands, and each look is a step.
#[test]
fn to_look_at_a_shape_is_a_step_also_where_it_cannot_stand() {
    let (many, letters) = (1_000_u64, 1_000_usize);
    let note = |number: u64| {
        let clock = 1_000_000 + 10 * number;
        without(
            unseen(&[(clock, format!("a-{number:03}"))]),
            &[(clock + 1, 1)],
        )
    };
    let notes: Vec<Remains> = (0..many).map(note).collect();
    let claims: Vec<(u64, u64)> = (0..many)
        .map(|number| (1_000_000 + 10 * number, 5))
        .collect();
    let work = work(&claims, &[(50, "a".repeat(letters))], &notes);
    assert_eq!((work.texts, work.found), (1_000, 0), "{work:?}");
    // And beside those: a step for each place where a text could begin, one for the letter that is read
    // there, and one for each shape when it is asked what it waits for.
    let looks = 1_000 * letters;
    let beside = work.steps - looks;
    assert!(
        (2 * letters + 1_000..2 * letters + 1_100).contains(&beside),
        "{work:?}"
    );
    assert!(work.read <= work.steps, "{work:?}");
}

/// A thousand texts "a", and the page has one "a" that is later than the first of them only. That one is
/// taken out of the list of those that are waited for, and the others move up: a step for each.
#[test]
fn the_texts_behind_one_that_is_found_move_up_for_a_step_each() {
    let clock = |number: u64| {
        if number == 0 { 10 } else { 1_000 + 10 * number }
    };
    let notes: Vec<Remains> = (0..1_000)
        .map(|number| Remains::new(unseen(&[(clock(number), "a")])))
        .collect();
    let claims: Vec<(u64, u64)> = (0..1_000).map(|number| (clock(number), 1)).collect();
    let work = work(&claims, &[(500, "a".to_owned())], &notes);
    assert_eq!((work.texts, work.found), (1_000, 1), "{work:?}");
    assert!((999..1_300).contains(&work.steps), "{work:?}");
}

/// A log of two thousand equal lines was pasted in one go, and its page puts it back as one string. A
/// copy of it could begin wherever a line begins, and has room at the first of them only. Nothing is read
/// for a text that is longer than the rest of its writing: the log is read twice and not a thousand
/// times, once for where a text could begin and once as the text that it is. The same when a few letters
/// have gone from it since, of which the page has heard or not.
#[test]
fn nothing_is_read_for_a_text_that_is_longer_than_the_rest_of_its_writing() {
    let log = "12:00:00 ERROR connection refused\n".repeat(2_000);
    let letters = log.chars().count();
    let whole = Remains::new(unseen(&[(10, log.as_str())]));
    let with_less = without(unseen(&[(10, log.as_str())]), &[(15, 3)]);
    let heard = format!("{}{}", &log[..5], &log[8..]);
    for (note, page) in [
        (whole, &log),
        (with_less.clone(), &log),
        (with_less, &heard),
    ] {
        let work = work(
            &[(10, letters as u64)],
            &[(1_000_000, page.clone())],
            &[note],
        );
        assert_eq!((work.texts, work.found), (1, 1), "{work:?}");
        assert!(work.read <= 2 * letters, "{work:?}");
        // A step for each letter that is read and for each place where a text could begin, and one to
        // ask at each line whether the log has room there.
        let beside = work.steps - 3 * letters;
        assert!((2_000..2_200).contains(&beside), "{work:?}");
    }
}

/// A log was pasted into one block in two goes, four hundred lines and six hundred, all the same line.
/// The two are neighbours in their note, and the page writes them as one string. They are looked for as
/// one text, which has room at one place. Range by range each could begin at hundreds of lines, and to
/// compare them there takes more steps than a claim has.
#[test]
fn texts_that_are_neighbours_in_a_note_are_looked_for_as_one() {
    let line = "12:00:00 ERROR connection refused\n";
    let (first, second) = (line.repeat(400), line.repeat(600));
    let letters = first.len() + second.len();
    let note = Remains::new(unseen(&[(10, first.as_str()), (100_000, second.as_str())]));
    let claims = [(10, first.len() as u64), (100_000, second.len() as u64)];
    let work = work(&claims, &[(1_000_000, first.clone() + &second)], &[note]);
    assert_eq!((work.texts, work.found), (2, 2), "{work:?}");
    assert!(
        work.read <= 3 * letters && work.steps <= 8 * letters,
        "{work:?}"
    );
}

/// Whether neighbours stand nowhere is known when all places are. Here the two pastes come behind more
/// places of a letter than are weighed at once: that they are not among the first of them does not end
/// the look. Nor does the "z" stand nowhere in the next look, because it is found and waited for no more.
#[test]
fn whether_neighbours_stand_nowhere_is_asked_when_all_places_are_known() {
    let line = "12:00:00 ERROR connection refused\n";
    let (first, second) = (line.repeat(400), line.repeat(600));
    let notes = [
        Remains::new(unseen(&[(1, "z")])),
        Remains::new(unseen(&[(10, first.as_str()), (100_000, second.as_str())])),
    ];
    let pastes = [(10, first.len() as u64), (100_000, second.len() as u64)];
    let claims = [(1, 1), pastes[0], pastes[1]];
    let page = [
        (1_000_000, "z".repeat(MOST_PLACES + 5_000)),
        (2_000_000, first.clone() + &second),
    ];
    let work = work(&claims, &page, &notes);
    assert_eq!((work.texts, work.found), (3, 3), "{work:?}");
}

/// A log is waited for that is newer than all that the page writes, so it can stand nowhere. The page has
/// the same lines, twice as many: by its length the log would have room at each line of the first half.
/// Nothing is read for a text where none like it is waited for, and the page is read once.
#[test]
fn nothing_is_read_where_no_text_of_those_letters_can_stand() {
    let log = "12:00:00 ERROR connection refused\n".repeat(1_000);
    let letters = log.len();
    let note = Remains::new(unseen(&[(10_000_000, log.as_str())]));
    let page = [(10, log.clone() + &log)];
    let work = work(&[(10_000_000, letters as u64)], &page, &[note]);
    assert_eq!((work.texts, work.found), (1, 0), "{work:?}");
    assert!(work.read <= 2 * letters, "{work:?}");
    assert!(work.steps <= 3 * 2 * letters, "{work:?}");
}

/// A line has gone from between the two pastes since, and the page has not heard of it. It writes the
/// line where it was: what went from between two neighbours stood between them, and they are one text
/// with it as without it.
#[test]
fn neighbours_are_one_text_also_with_what_has_gone_from_between_them() {
    let line = "12:00:00 ERROR connection refused\n";
    let (first, second) = (line.repeat(400), line.repeat(600));
    let parts = [
        (10, first.as_str()),
        (50_000, "gone\n"),
        (100_000, second.as_str()),
    ];
    let note = without(unseen(&parts), &[(50_000, 5)]);
    let claims = [(10, first.len() as u64), (100_000, second.len() as u64)];
    let letters = first.len() + second.len();
    for page in [first.clone() + "gone\n" + &second, first.clone() + &second] {
        let work = work(&claims, &[(1_000_000, page)], std::slice::from_ref(&note));
        assert_eq!((work.texts, work.found), (2, 2), "{work:?}");
        assert!(work.read <= 3 * letters, "{work:?}");
    }
}

/// Twelve lines of "ha" and "ho", each typed in four goes. Each go is a text, and reads like a part of
/// every line: one by one there are more ways to tell them apart than a claim has steps. As neighbours
/// each line is one text, and stands where the page wrote it.
#[test]
fn lines_of_the_same_few_words_are_told_apart_as_what_they_are_together() {
    let word = |line: u64, go: u64, at: u64| {
        if (5 * line + 3 * go + at).is_multiple_of(3) {
            "ho "
        } else {
            "ha "
        }
    };
    let (mut notes, mut claims, mut page) = (Vec::new(), Vec::new(), Vec::new());
    for line in 0..12_u64 {
        let goes = (0..4_u64).map(|go| {
            let words = (0..1 + (line + go) % 3).map(|at| word(line, go, at));
            (1_000 * (line + 1) + 100 * go, words.collect::<String>())
        });
        let goes: Vec<(u64, String)> = goes.collect();
        claims.extend(goes.iter().map(|(clock, go)| (*clock, go.len() as u64)));
        let all: String = goes.iter().map(|(_, go)| go.as_str()).collect();
        page.push((1_000_000 + 1_000 * line, all));
        notes.push(Remains::new(unseen(&goes)));
    }
    let work = work(&claims, &page, &notes);
    assert_eq!((work.texts, work.found), (48, 48), "{work:?}");
    assert!(work.steps <= 100_000, "{work:?}");
}

/// A text of one range is a passage by itself. When no passage is several texts, they are looked for
/// once: there is nothing that a second look could find otherwise. For each letter of the page a step
/// where a text could begin and one to read it, one for the shape that is asked what it waits for, and
/// what it takes to weigh no place.
#[test]
fn texts_without_neighbours_are_looked_for_once() {
    let note = Remains::new(unseen(&[(10, "a")]));
    let work = work(&[(10, 1)], &[(50, "z".repeat(1_000))], &[note]);
    assert_eq!((work.texts, work.found), (1, 0), "{work:?}");
    assert!((2_001..2_100).contains(&work.steps), "{work:?}");
}

/// An "a" and a "b" are neighbours in their note, and the page has neither. They are looked for as one
/// text, which stands nowhere: that is known when the page was read once, and nothing is weighed. Then
/// they are looked for one by one, with the steps that are left of those that the claim has.
#[test]
fn the_look_for_neighbours_takes_its_steps_from_those_of_the_claim() {
    let page = [(50, "z".repeat(1_000))];
    let alone = Remains::new(unseen(&[(10, "a")]));
    let alone = work(&[(10, 1)], &page, &[alone]);
    let both = Remains::new(unseen(&[(10, "a"), (20, "b")]));
    let both = work(&[(10, 1), (20, 1)], &page, &[both]);
    assert_eq!((both.texts, both.found), (2, 0), "{both:?}");
    // As one text: the page is read, and one shape is asked. One by one: as for a text alone, and one
    // more shape is asked.
    assert_eq!(both.steps, (2_000 + 1) + (alone.steps + 1), "{both:?}");
}

/// Five letters are waited for, and each stands at a thousand places: to weigh those against each other
/// takes hundreds of thousands of steps. With them a long text and its neighbour are waited for, which
/// stand nowhere. As one text they are looked for first, and neighbours count when all of them are found:
/// so nothing is weighed for that look, and the claim takes little more than the letters alone do.
#[test]
fn nothing_is_weighed_for_neighbours_of_which_one_stands_nowhere() {
    let mut notes = Vec::new();
    let mut claims = Vec::new();
    for (number, letter) in (0..).zip(["a", "b", "c", "d", "e"]) {
        notes.push(Remains::new(unseen(&[(6_000 + 10 * number, letter)])));
        claims.push((6_000 + 10 * number, 1));
    }
    let page = [(50_000, "abcde".repeat(1_000))];
    let alone = work(&claims, &page, &notes);
    assert_eq!((alone.texts, alone.found), (5, 5), "{alone:?}");
    assert!(alone.steps > 300_000, "{alone:?}");
    let long = "0123456789".repeat(100);
    notes.push(Remains::new(unseen(&[(10, long.as_str()), (5_000, "!")])));
    claims.extend([(10, 1_000), (5_000, 1)]);
    let both = work(&claims, &page, &notes);
    assert_eq!((both.texts, both.found), (7, 5), "{both:?}");
    // The page is read a few times more: for the first look, and for the two that are left.
    assert!(both.steps < alone.steps + 40_000, "{alone:?} {both:?}");
}

/// The page writes the first paste of a log and not the second. As one text the two are nowhere, so
/// nothing was found by that look, and each is looked for by itself: the first has arrived.
#[test]
fn neighbours_that_are_not_all_there_are_looked_for_one_by_one() {
    let (first, second) = ("12:00 one\n".repeat(3), "12:00 two\n".repeat(3));
    let note = Remains::new(unseen(&[(10, first.as_str()), (1_000, second.as_str())]));
    let claims = [(10, first.len() as u64), (1_000, second.len() as u64)];
    let work = work(&claims, &[(50_000, first.clone())], &[note]);
    assert_eq!((work.texts, work.found), (2, 1), "{work:?}");
}

/// Whether a text is certain is asked of all the places where its letters begin. When there are more
/// places than are weighed at once, some are not known yet, and nothing is certain: here "b" is waited
/// for three times and stands at three of the first places, and at one more behind seventy thousand others.
/// To take those three for certain would leave "ab" without a place.
#[test]
fn nothing_is_certain_while_not_all_places_are_known() {
    let texts = [(1, "b"), (2, "b"), (3, "b"), (10, "ab"), (20, "z")];
    let texts = texts.map(|text| unseen(&[text]));
    let claims = [(1, 1), (2, 1), (3, 1), (10, 2), (20, 1)];
    let page = "ababb".to_owned() + &"z".repeat(MOST_PLACES + 5_000) + "b";
    assert_eq!(left(&texts, &claims, &[(50, page.as_str())]), [""; 5]);
}
