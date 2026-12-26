use zettel_doc::engine::ClientId;

use super::*;

fn unseen(parts: &[(u64, &str)]) -> UnseenText {
    let range = |(clock, text): &(u64, &str)| {
        let units = text.encode_utf16().count() as u64;
        *clock..clock + units
    };
    UnseenText {
        client: ClientId::new(7).unwrap(),
        clocks: parts.iter().map(range).collect(),
        text: parts.iter().map(|(_, text)| *text).collect(),
        element: None,
        block: None,
        after: None,
    }
}

fn added(parts: &[(u64, &str)]) -> Vec<AddedText> {
    let part = |(clock, text): &(u64, &str)| AddedText {
        clock: *clock,
        text: (*text).to_owned(),
    };
    parts.iter().map(part).collect()
}

/// What is left of the texts.
fn left(texts: &[UnseenText], claims: &[(u64, u64)], parts: &[(u64, &str)]) -> Vec<String> {
    let claims = claims.iter().map(|(clock, length)| *clock..clock + length);
    let rescue = Rescue::new(claims.collect()).unwrap();
    let clocks = arrived(&rescue, &added(parts), texts.iter());
    let left = texts.iter().map(|text| {
        let mut text = text.clone();
        text.take_out(&clocks);
        text.text
    });
    left.collect()
}

#[test]
fn each_named_range_is_decided_for_itself() {
    let text = [unseen(&[(10, "hello world")])];
    let page = [(50, "hello ")];
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world"]);
    assert_eq!(left(&text, &[(10, 6), (16, 5)], &page), ["world"]);
    assert_eq!(left(&text, &[(10, 6)], &[(50, "hello world")]), ["world"]);
}

/// The author had typed in the middle of the text, which was lost with it.
#[test]
fn only_what_is_named_as_well_may_be_in_between() {
    let text = [unseen(&[(10, "hello world")]), unseen(&[(30, "big ")])];
    let page = [(50, "hello big world")];
    assert_eq!(left(&text, &[(10, 11), (30, 4)], &page), ["", ""]);
    assert_eq!(left(&text, &[(10, 6), (16, 5), (30, 4)], &page), ["", ""]);
    assert_eq!(left(&text, &[(10, 6), (16, 5)], &page), ["", "big "]);
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world", "big "]);
    // The order has to be the same.
    let page = [(50, "world"), (60, "hello ")];
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world", "big "]);
}

/// Each text was typed into the middle of the one before.
#[test]
fn texts_in_texts_in_texts_are_found() {
    let texts = [(10, "aaaaaaaa"), (20, "bbbbbb"), (30, "cccc"), (40, "dd")];
    let texts = texts.map(|text| unseen(&[text]));
    let claims = [(10, 8), (20, 6), (30, 4), (40, 2)];
    let page = [(50, "aaaabbbccddccbbbaaaa")];
    assert_eq!(left(&texts, &claims, &page), ["", "", "", ""]);
}

/// Somebody has deleted a word on purpose after the author's page had put all of it back. There is no
/// note of that word any more, but the page has named it.
#[test]
fn as_much_as_was_named_and_is_not_known_may_be_in_between() {
    let text = [unseen(&[(3, "w3;"), (9, "w6;")])];
    let page = [(50, "w3;w4;w6;")];
    assert_eq!(left(&text, &[(3, 9)], &page), [""]);
    assert_eq!(left(&text, &[(3, 3), (6, 3), (9, 3)], &page), [""]);
    assert_eq!(left(&text, &[(3, 6), (9, 3)], &page), [""]);
    // In one range, the two belong together. And here nothing says what else there is.
    let text = [unseen(&[(3, "hello world")])];
    assert_eq!(
        left(&text, &[(3, 11)], &[(50, "hello big world")]),
        ["hello world"]
    );
    assert_eq!(
        left(&text, &[(3, 11), (30, 4)], &[(50, "hello big world")]),
        [""]
    );
    // Not more than that, and it counts once.
    assert_eq!(
        left(&text, &[(3, 11), (30, 3)], &[(50, "hello big world")]),
        ["hello world"]
    );
    let texts = [unseen(&[(3, "ab")]), unseen(&[(6, "cd")])];
    let page = [(50, "a-b"), (60, "c-d")];
    assert_eq!(
        left(&texts, &[(3, 2), (6, 2), (30, 1)], &page)
            .concat()
            .len(),
        2
    );
}

/// Two words of the same length, and one between them that is not known any more.
#[test]
fn what_stands_together_is_found_before_letters_are_passed_over() {
    let texts = [unseen(&[(9, "w8;")]), unseen(&[(2, "w3;")])];
    let page = [(50, "w6;w8;w3;")];
    assert_eq!(left(&texts, &[(6, 6), (2, 3)], &page), ["", ""]);
    // And if letters have to be passed over, as few as possible.
    let texts = [unseen(&[(2, "ab")]), unseen(&[(6, "a")])];
    let page = [(50, "a--a-b")];
    assert_eq!(left(&texts, &[(2, 2), (6, 1), (30, 9)], &page), ["", ""]);
    // The longer text could have the letter that the shorter one needs.
    let texts = [unseen(&[(1, "abc")]), unseen(&[(7, "c;")])];
    let page = [(50, "ab-c;c")];
    assert_eq!(left(&texts, &[(1, 3), (7, 2), (30, 3)], &page), ["", ""]);
    // Passing over two where one is enough would leave too few for the other text.
    let texts = [unseen(&[(1, "ab")]), unseen(&[(7, "cd")])];
    let page = [(50, "a--b"), (60, "a-b"), (70, "c--d")];
    assert_eq!(left(&texts, &[(1, 2), (7, 2), (30, 3)], &page), ["", ""]);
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
    // An editor may join what it names.
    assert_eq!(
        left(&text, &[(10, 11), (30, 4)], &[(50, "hello big world")]),
        [""]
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
    // Half of one is none.
    assert_eq!(left(&text, &[(11, 2)], &[(50, "🔥x")]), ["🔥"]);
}

#[test]
fn a_crafted_claim_costs_little() {
    // Every place on the page looks right for a long time.
    let wanted: Vec<_> = format!("{}b", "a".repeat(2_000)).chars().collect();
    let mut page = Added::new(&added(&[(1, &"a".repeat(100_000))]), 1_000);
    assert!(page.find(&wanted, 0, 1_000).is_none());
    let left = page.steps;
    assert!(left <= 2 * wanted.len(), "{left}");
    // From now on nothing is looked for any more.
    for _ in 0..1_000 {
        assert!(page.find(&wanted, 0, 1_000).is_none());
    }
    assert!(page.steps <= left);
}
