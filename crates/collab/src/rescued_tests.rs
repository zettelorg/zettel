use zettel_doc::engine::{ClientId, Remains, Stands, UnseenText};

use super::*;

/// A note of text that reads like this: each part with the clock of its first letter.
pub(super) fn unseen<S: AsRef<str>>(parts: &[(u64, S)]) -> UnseenText {
    let range = |(clock, text): &(u64, S)| {
        let units = text.as_ref().encode_utf16().count() as u64;
        *clock..clock + units
    };
    UnseenText {
        client: ClientId::new(7).unwrap(),
        clocks: parts.iter().map(range).collect(),
        text: parts.iter().map(|(_, text)| text.as_ref()).collect(),
        element: None,
        block: None,
        after: None,
    }
}

/// A text into which something was typed later, as it reads then: what stands in front of that, what was
/// typed, and what stands behind it. `at` counts letters of one UTF-16 unit.
pub(super) fn typed_into(
    (clock, text): (u64, &str),
    at: usize,
    typed: (u64, &str),
) -> Vec<(u64, String)> {
    let (front, behind) = text.split_at(at);
    let parts = [(clock, front), typed, (clock + at as u64, behind)];
    let parts = parts.into_iter().filter(|(_, text)| !text.is_empty());
    parts
        .map(|(clock, text)| (clock, text.to_owned()))
        .collect()
}

/// Types into text that reads like this, in front of its letter with this number.
pub(super) fn type_into(parts: &mut Vec<(u64, String)>, mut at: usize, typed: (u64, &str)) {
    let mut index = 0;
    while let Some((_, text)) = parts.get(index).filter(|(_, text)| text.len() < at) {
        at -= text.len();
        index += 1;
    }
    let Some((clock, text)) = parts.get(index).cloned() else {
        parts.push((typed.0, typed.1.to_owned()));
        return;
    };
    parts.splice(index..=index, typed_into((clock, &text), at, typed));
}

/// What an editor names of text that reads like this: each part by itself, because the next one was
/// typed at another time.
pub(super) fn named<S: AsRef<str>>(parts: &[(u64, S)]) -> Vec<(u64, u64)> {
    let units = |text: &S| text.as_ref().encode_utf16().count() as u64;
    let named = parts.iter().map(|(clock, text)| (*clock, units(text)));
    named.collect()
}

/// How it reads.
pub(super) fn read<S: AsRef<str>>(parts: &[(u64, S)]) -> String {
    parts.iter().map(|(_, text)| text.as_ref()).collect()
}

/// Strings that an update writes, each somewhere else.
pub(super) fn added<S: AsRef<str>>(parts: &[(u64, S)]) -> Vec<AddedText> {
    let parts = parts.iter().map(std::slice::from_ref);
    written(&parts.collect::<Vec<_>>())
}

/// What an update writes: the strings of each stretch stand one behind the other, as one text.
pub(super) fn written<S: AsRef<str>>(writings: &[&[(u64, S)]]) -> Vec<AddedText> {
    let stretch = |parts: &&[(u64, S)]| {
        let stands = [Stands::Apart]
            .into_iter()
            .chain(std::iter::repeat(Stands::Behind));
        let parts = parts.iter().zip(stands);
        let parts = parts.map(|((clock, text), stands)| AddedText {
            clock: *clock,
            text: text.as_ref().to_owned(),
            stands,
        });
        parts.collect::<Vec<_>>()
    };
    writings.iter().flat_map(stretch).collect()
}

/// A note of this text, from which these clocks have gone since: somebody has deleted them on purpose.
pub(super) fn without(text: UnseenText, gone: &[(u64, u64)]) -> Remains {
    let mut note = Remains::new(text);
    let gone = gone.iter().map(|(clock, length)| *clock..clock + length);
    let mut gone: Vec<_> = gone.collect();
    gone.sort_unstable_by_key(|range| range.start);
    note.take_out(&gone);
    note
}

pub(super) fn rescue(claims: &[(u64, u64)]) -> Rescue {
    let claims = claims.iter().map(|(clock, length)| *clock..clock + length);
    Rescue::new(claims.collect()).unwrap()
}

/// What is left of the notes.
pub(super) fn left_of(
    notes: &[Remains],
    claims: &[(u64, u64)],
    added: &[AddedText],
) -> Vec<String> {
    let (clocks, _) = arrived(&rescue(claims), added, &notes.iter().collect::<Vec<_>>());
    let left = notes.iter().map(|note| {
        let mut note = note.clone();
        note.take_out(&clocks);
        note.text().text
    });
    left.collect()
}

/// What is left of the texts, of which nothing has gone, when each string is written somewhere else.
pub(super) fn left(
    texts: &[UnseenText],
    claims: &[(u64, u64)],
    parts: &[(u64, &str)],
) -> Vec<String> {
    let notes: Vec<_> = texts.iter().cloned().map(Remains::new).collect();
    left_of(&notes, claims, &added(parts))
}

#[test]
fn each_named_range_is_decided_for_itself() {
    let text = [unseen(&[(10, "hello world")])];
    let page = [(50, "hello ")];
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world"]);
    assert_eq!(left(&text, &[(10, 6), (16, 5)], &page), ["world"]);
    assert_eq!(left(&text, &[(10, 6)], &[(50, "hello world")]), ["world"]);
}

/// The author had typed a word in the middle of the text, which was lost with it. An editor names what
/// stands in front of the word, the word, and what stands behind it.
#[test]
fn what_was_typed_into_a_text_is_named_by_itself() {
    let text = [unseen(&[(10, "hello world")]), unseen(&[(30, "big ")])];
    let page = [(50, "hello big world")];
    assert_eq!(left(&text, &[(10, 6), (16, 5), (30, 4)], &page), ["", ""]);
    assert_eq!(left(&text, &[(10, 6), (16, 5)], &page), ["", "big "]);
    // A page that names the text as one, although the word stands in it now and its note does not know
    // that: nobody says where the word stood. The text has not arrived, and comes a second time.
    assert_eq!(
        left(&text, &[(10, 11), (30, 4)], &page),
        ["hello world", ""]
    );
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world", "big "]);
    // The order has to be the same.
    let page = [(50, "world"), (60, "hello ")];
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world", "big "]);
}

/// The update brings a text for a block that is gone, and names it, but does not put it back. Its
/// letters are no copy of another text that has the same ones.
#[test]
fn what_is_lost_itself_is_no_proof() {
    let texts = [unseen(&[(5, "abc")]), unseen(&[(10, "abc")])];
    let claims = [(5, 3), (10, 3)];
    assert_eq!(left(&texts, &claims, &[(10, "abc")]), ["abc", "abc"]);
    // It is there again, and it was itself a copy of the first.
    assert_eq!(left(&texts, &claims, &[(10, "abc"), (20, "abc")]), ["", ""]);
    assert_eq!(left(&texts, &claims, &[(10, "abcabc")]), ["", ""]);
    // Neither does what somebody has typed in front of it make another text of the two.
    let two = [unseen(&[(1, "abcd")]), unseen(&[(10, "cd")])];
    let page = [(8, "ab"), (10, "cd")];
    assert_eq!(left(&two, &[(1, 4), (10, 2)], &page), ["abcd", "cd"]);
    // Nobody knows what became of the letters of a range without a note.
    let first = &texts[..1];
    assert_eq!(left(first, &claims, &[(10, "abc")]), ["abc"]);
    assert_eq!(left(first, &claims[..1], &[(10, "abc")]), [""]);
    // Half of a text is back, and only that half proves anything.
    let texts = [
        unseen(&[(1, "a")]),
        unseen(&[(2, "b")]),
        unseen(&[(10, "ab")]),
    ];
    let claims = [(1, 1), (2, 1), (10, 1), (11, 1)];
    let page = [(10, "ab"), (20, "b")];
    assert_eq!(left(&texts, &claims, &page).concat(), "aa");
}

/// Each text was typed into the middle of the one before, and has a note of its own. An editor names
/// the halves of each.
#[test]
fn texts_in_texts_in_texts_are_found() {
    let texts = [(10, "aaaaaaaa"), (20, "bbbbbb"), (30, "cccc"), (40, "dd")];
    let texts = texts.map(|text| unseen(&[text]));
    let page = [(50, "aaaabbbccddccbbbaaaa")];
    let halves = [
        (10, 4),
        (14, 4),
        (20, 3),
        (23, 3),
        (30, 2),
        (32, 2),
        (40, 2),
    ];
    assert_eq!(left(&texts, &halves, &page), ["", "", "", ""]);
    // Named as whole texts, only the innermost one is there.
    let whole = [(10, 8), (20, 6), (30, 4), (40, 2)];
    assert_eq!(
        left(&texts, &whole, &page),
        ["aaaaaaaa", "bbbbbb", "cccc", ""]
    );
}

/// Somebody has deleted a word on purpose after the text had died. The author's page has not heard of that
/// and puts back all that it saw. The note knows what went from it.
#[test]
fn what_has_gone_from_a_note_since_may_be_in_between() {
    let note = [without(unseen(&[(3, "w3;w4;w6;")]), &[(6, 3)])];
    let page = added(&[(50, "w3;w4;w6;")]);
    for claims in [&[(3, 9)][..], &[(3, 3), (6, 3), (9, 3)], &[(3, 6), (9, 3)]] {
        assert_eq!(left_of(&note, claims, &page), [""], "{claims:?}");
    }
    // The page has heard of it, and puts back what is left.
    assert_eq!(left_of(&note, &[(3, 9)], &added(&[(50, "w3;w6;")])), [""]);
    // Another word is not what went.
    let other = added(&[(50, "w3;w5;w6;")]);
    assert_eq!(left_of(&note, &[(3, 9)], &other), ["w3;w6;"]);
    // What was named and no note has ever known says nothing, however many letters it has.
    let text = [unseen(&[(3, "hello world")])];
    let page = [(50, "hello big world")];
    assert_eq!(left(&text, &[(3, 11)], &page), ["hello world"]);
    assert_eq!(left(&text, &[(3, 11), (30, 4)], &page), ["hello world"]);
    assert_eq!(left(&text, &[(3, 11), (30, 900)], &page), ["hello world"]);
}

/// A letter has gone from a text that stands in another.
#[test]
fn a_text_from_which_a_letter_has_gone_can_stand_in_another() {
    let notes = [
        Remains::new(unseen(&[(1, "abcd")])),
        without(unseen(&[(10, "x-y")]), &[(11, 1)]),
    ];
    let claims = [(1, 2), (3, 2), (10, 3)];
    let page = added(&[(50, "abx-ycd")]);
    assert_eq!(left_of(&notes, &claims, &page), ["", ""]);
    assert_eq!(
        left_of(&notes, &claims, &added(&[(50, "abxycd")])),
        ["", ""]
    );
    // One letter went, and two are no stretch of it.
    let page = added(&[(50, "abx--ycd")]);
    assert_eq!(left_of(&notes, &claims, &page), ["", "xy"]);
}

/// Two words of the same length, and one between them of which nobody knows anything.
#[test]
fn what_stands_together_is_found_whatever_is_beside_it() {
    let texts = [unseen(&[(9, "w8;")]), unseen(&[(2, "w3;")])];
    let page = [(50, "w6;w8;w3;")];
    assert_eq!(left(&texts, &[(6, 6), (2, 3)], &page), ["", ""]);
    // A letter has gone from a text, and the same letter is another text beside it.
    let notes = [
        without(unseen(&[(2, "a-b")]), &[(3, 1)]),
        Remains::new(unseen(&[(6, "a")])),
    ];
    let page = added(&[(50, "a--a-b")]);
    assert_eq!(left_of(&notes, &[(2, 3), (6, 1)], &page), ["", ""]);
    // "c;" was typed in front of the last letter. The "c" that it begins with is not that letter.
    let notes = [
        without(unseen(&[(1, "ab-c")]), &[(3, 1)]),
        Remains::new(unseen(&[(7, "c;")])),
    ];
    let page = added(&[(50, "ab-c;c")]);
    let claims = [(1, 3), (4, 1), (7, 2)];
    assert_eq!(left_of(&notes, &claims, &page), ["", ""]);
}

/// A browser named two words and sent one, and its author typed another that has the same letters.
#[test]
fn letters_from_all_over_the_place_are_no_text() {
    let text = [unseen(&[(6, "w2;"), (2, "w1;")])];
    let page = [(50, "w2;"), (60, "w10;")];
    assert_eq!(left(&text, &[(6, 3), (2, 3)], &page), ["w1;"]);
}

#[test]
fn the_text_reads_in_another_order_than_its_clocks() {
    // "big " was typed into the middle, later than the rest.
    let text = [unseen(&[(10, "hello "), (30, "big "), (16, "world")])];
    let claims = [(10, 6), (30, 4), (16, 5)];
    assert_eq!(left(&text, &claims, &[(50, "hello big world")]), [""]);
    // The note knows where the word stood, however the page names what is around it.
    assert_eq!(
        left(&text, &[(10, 11), (30, 4)], &[(50, "hello big world")]),
        [""]
    );
    // A letter that is waited for and not named ends a text as well: what is around it is two texts.
    assert_eq!(
        left(&text, &[(10, 11)], &[(50, "hello big world")]),
        ["big "]
    );
}

#[test]
fn only_letters_under_later_clocks_are_a_copy() {
    let text = [unseen(&[(10, "late")])];
    assert_eq!(left(&text, &[(10, 4)], &[(10, "late")]), ["late"]);
    assert_eq!(left(&text, &[(10, 4)], &[(2, "late")]), ["late"]);
    assert_eq!(left(&text, &[(10, 4)], &[(10, "late"), (20, "late")]), [""]);
    // Also when both are in one part.
    assert_eq!(left(&text, &[(10, 4)], &[(8, "🔥latelate")]), [""]);
    assert_eq!(left(&text, &[(10, 4)], &[(8, "🔥latelat")]), ["late"]);
}

#[test]
fn each_added_letter_counts_once() {
    let texts = [unseen(&[(10, "a")]), unseen(&[(20, "a")])];
    let claims = [(10, 1), (20, 1)];
    assert_eq!(left(&texts, &claims, &[(50, "a")]).concat(), "a");
    assert_eq!(left(&texts, &claims, &[(50, "aa")]).concat(), "");
}

#[test]
fn a_letter_does_not_take_the_place_of_a_word() {
    let texts = [unseen(&[(10, "a")]), unseen(&[(20, "banana")])];
    let claims = [(10, 1), (20, 6)];
    assert_eq!(left(&texts, &claims, &[(50, "bananaa")]).concat(), "");
    assert_eq!(left(&texts, &claims, &[(50, "banana")]), ["a", ""]);
}

#[test]
fn nothing_that_is_not_named_is_touched() {
    let texts = [unseen(&[(10, "a")]), unseen(&[(20, "b")])];
    assert_eq!(left(&texts, &[(10, 1), (999, 5)], &[(50, "ab")]), ["", "b"]);
}

#[test]
fn an_emoji_is_one_letter() {
    let text = [unseen(&[(10, "🔥x")])];
    assert_eq!(left(&text, &[(10, 3)], &[(50, "🔥x")]), [""]);
    // It has the same first half, and is another one.
    assert_eq!(left(&text, &[(10, 3)], &[(50, "🔦x")]), ["🔥x"]);
    // Half of one is none, whichever half is named.
    assert_eq!(left(&text, &[(11, 2)], &[(50, "🔥x")]), ["🔥"]);
    assert_eq!(left(&text, &[(10, 1)], &[(50, "🔥x")]), ["🔥x"]);
}

/// Half of an emoji has gone from a note. What is left of it is no letter, and nobody waits for it: the
/// text around it has arrived without.
#[test]
fn an_emoji_of_which_half_has_gone_is_not_waited_for() {
    let note = [without(unseen(&[(10, "a🔥b")]), &[(12, 1)])];
    let (clocks, _) = arrived(&rescue(&[(10, 4)]), &added(&[(50, "ab")]), &[&note[0]]);
    assert_eq!(clocks, [10..11, 13..14]);
    // With the emoji, as the page saw it.
    let (clocks, _) = arrived(&rescue(&[(10, 4)]), &added(&[(50, "a🔥b")]), &[&note[0]]);
    assert_eq!(clocks, [10..11, 13..14]);
}

/// "abab" was typed in two halves, and between the two somebody typed "abab" elsewhere, which is lost as
/// well. The update brings that one itself and a copy of it. When the copy is found, its own letters are
/// free to be the copy of something else: not of the first text, whose second half is later than they are.
#[test]
fn letters_that_were_written_before_the_end_of_a_text_are_no_copy_of_it() {
    let texts = [unseen(&[(10, "ab"), (18, "ab")]), unseen(&[(13, "abab")])];
    let page = [(13, "abab"), (50, "abab")];
    assert_eq!(left(&texts, &[(10, 10)], &page), ["abab", ""]);
    // Both are found when there is a copy of each.
    let page = [(13, "abab"), (50, "abab"), (60, "abab")];
    assert_eq!(left(&texts, &[(10, 10)], &page), ["", ""]);
}

/// A clock is named once, however often a page names it: a range in another one names nothing, and
/// neither does what two of them have in common.
#[test]
fn a_clock_that_is_named_twice_is_named_once() {
    let ranges = rescue(&[(0, 10), (2, 2), (5, 3), (20, 1)]).sorted();
    assert_eq!(ranges, [0..10, 20..21]);
    let ranges = rescue(&[(5, 10), (0, 7), (6, 2), (12, 8)]).sorted();
    assert_eq!(ranges, [0..7, 7..15, 15..20]);
}
