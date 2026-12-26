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

#[test]
fn something_may_have_been_typed_in_between() {
    let text = [unseen(&[(10, "hello world")])];
    assert_eq!(left(&text, &[(10, 11)], &[(50, "hello big world")]), [""]);
    // But the order has to be the same.
    let page = [(50, "world"), (60, "hello ")];
    assert_eq!(left(&text, &[(10, 11)], &page), ["hello world"]);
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
    let mut page = Added::new(&added(&[(1, &"a".repeat(100_000))]));
    assert_eq!(page.together(&wanted, 0), None);
    let left = page.steps;
    assert!(left < wanted.len(), "{left}");
    // From now on nothing is looked for any more.
    for _ in 0..1_000 {
        assert_eq!(page.together(&wanted, 0), None);
        assert_eq!(page.apart(&wanted, 0), None);
    }
    assert!(page.steps <= left);
}
