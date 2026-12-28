use zettel_doc::engine::ClientId;

use super::*;

pub(super) fn unseen(parts: &[(u64, &str)]) -> UnseenText {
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

pub(super) fn added(parts: &[(u64, &str)]) -> Vec<AddedText> {
    let part = |(clock, text): &(u64, &str)| AddedText {
        clock: *clock,
        text: (*text).to_owned(),
    };
    parts.iter().map(part).collect()
}

/// What is left of the texts.
pub(super) fn left(
    texts: &[UnseenText],
    claims: &[(u64, u64)],
    parts: &[(u64, &str)],
) -> Vec<String> {
    let claims = claims.iter().map(|(clock, length)| *clock..clock + length);
    let rescue = Rescue::new(claims.collect()).unwrap();
    let (clocks, _) = arrived(&rescue, &added(parts), texts);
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

/// A letter that nobody knows is in a text that is in another. That one has too much in between until
/// the inner one is found.
#[test]
fn a_text_with_a_stranger_in_it_can_be_in_another() {
    let texts = [unseen(&[(1, "abcd")]), unseen(&[(10, "xy")])];
    let claims = [(1, 4), (10, 2), (30, 2)];
    assert_eq!(left(&texts, &claims, &[(50, "abx-ycd")]), ["", ""]);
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
    for page in [
        [(50, "a--b"), (60, "a-b"), (70, "c--d")],
        [(50, "a-b"), (60, "a--b"), (70, "c--d")],
    ] {
        assert_eq!(left(&texts, &[(1, 2), (7, 2), (30, 3)], &page), ["", ""]);
        let texts = [unseen(&[(1, "cd")]), unseen(&[(7, "ab")])];
        assert_eq!(left(&texts, &[(1, 2), (7, 2), (30, 3)], &page), ["", ""]);
    }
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
    let mut page = Added::new(&added(&[(1, &"a".repeat(100_000))]), &[], 1_000);
    assert!(page.find(&wanted, 0, 1_000).is_none());
    let left = page.steps;
    assert!(left <= 2 * wanted.len(), "{left}");
    // From now on nothing is looked for any more.
    for _ in 0..1_000 {
        assert!(page.find(&wanted, 0, 1_000).is_none());
    }
    assert!(page.steps <= left);
}

/// Two letters only, so that nearly everything looks like something else.
pub(super) struct Game {
    pub(super) random: u64,
    pub(super) clock: u64,
}

impl Game {
    pub(super) fn below(&mut self, count: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 8) % count
    }

    pub(super) fn type_in(&mut self, len: u64) -> (u64, String) {
        let letters = (0..len).map(|_| if self.below(2) == 0 { 'a' } else { 'b' });
        let letters = letters.collect();
        let typed = (self.clock, letters);
        self.clock += len;
        typed
    }
}

/// Everything that is put back is found, whatever is in the same update: texts that are lost
/// themselves, and what somebody types beside it.
#[test]
fn whatever_an_honest_page_puts_back_is_found() {
    for seed in 1..20_000 {
        let random = seed * 0x9E37_79B9;
        let mut game = Game { random, clock: 1 };
        let old = 1 + game.below(3);
        let mut lost: Vec<_> = (0..old).map(|_| game.type_in(3)).collect();
        // This is new in the update, and comes too late.
        let mut added: Vec<_> = (0..game.below(3)).map(|_| game.type_in(3)).collect();
        lost.extend(added.clone());
        for (_, copy) in lost.clone() {
            added.push((game.clock, copy));
            game.clock += 3;
            if game.below(3) == 0 {
                let typed = 1 + game.below(3);
                added.push(game.type_in(typed));
            }
        }
        let texts: Vec<_> = lost
            .iter()
            .map(|(clock, text)| unseen(&[(*clock, text)]))
            .collect();
        let claims: Vec<_> = lost.iter().map(|(clock, _)| (*clock, 3)).collect();
        let added: Vec<_> = added
            .iter()
            .map(|(clock, text)| (*clock, text.as_str()))
            .collect();
        let left = left(&texts, &claims, &added);
        assert_eq!(left.concat(), "", "{lost:?} in {added:?}");
    }
}

/// A page that names what it lost, and puts back nothing: only what somebody happens to type can look
/// like it. What it lost never does.
#[test]
fn nothing_that_was_only_named_is_settled() {
    for seed in 1..20_000 {
        let random = seed * 0x9E37_79B9;
        let mut game = Game { random, clock: 1 };
        let count = 2 + game.below(4);
        let lost: Vec<_> = (0..count).map(|_| game.type_in(3)).collect();
        let is_new = usize::try_from(game.below(count)).unwrap();
        let texts: Vec<_> = lost
            .iter()
            .map(|(clock, text)| unseen(&[(*clock, text)]))
            .collect();
        let claims: Vec<_> = lost.iter().map(|(clock, _)| (*clock, 3)).collect();
        let added: Vec<_> = lost[is_new..]
            .iter()
            .map(|(clock, text)| (*clock, text.as_str()))
            .collect();
        let left = left(&texts, &claims, &added).concat();
        assert_eq!(left.len(), 3 * lost.len(), "{lost:?} in {added:?}");
    }
}

/// Somebody has deleted a thousand paragraphs, and their author's page puts all of them back at once.
#[test]
fn a_thousand_paragraphs_are_found() {
    let mut game = Game {
        random: 7,
        clock: 1,
    };
    let mut lost = Vec::new();
    for _ in 0..1_000 {
        let len = 50 + game.below(300);
        lost.push(game.type_in(len));
    }
    let texts: Vec<_> = lost
        .iter()
        .map(|(clock, text)| unseen(&[(*clock, text)]))
        .collect();
    let claims: Vec<_> = lost
        .iter()
        .map(|(clock, text)| (*clock, text.len() as u64))
        .collect();
    let end = game.clock;
    let added: Vec<_> = lost
        .iter()
        .map(|(clock, text)| (end + clock, text.as_str()))
        .collect();
    assert_eq!(left(&texts, &claims, &added).concat(), "");
}

/// Somebody types one letter into a sentence that is lost, before they hear of it. Their page puts back
/// what they see, in one piece, and names the sentence and the letter.
#[test]
fn a_letter_in_the_middle_of_a_sentence_doubles_nothing() {
    let sentence = "the letter e here";
    let mut doubled = Vec::new();
    for at in 0..=sentence.len() {
        for letter in "abehlrt ".chars() {
            let letter = letter.to_string();
            let texts = [unseen(&[(1, sentence)]), unseen(&[(50, &letter)])];
            let copy = format!("{}{letter}{}", &sentence[..at], &sentence[at..]);
            let claims = [(1, sentence.len() as u64), (50, 1)];
            let more = format!("{copy}, and more");
            for page in [
                // The letter itself is in the same update, or was in an earlier one.
                &[(50, letter.as_str()), (60, &copy)][..],
                &[(60, &copy)],
                // They have typed on behind it, or the same letter once more in another place.
                &[(60, &more)],
                &[(60, &copy), (90, &letter)],
            ] {
                if !left(&texts, &claims, page).concat().is_empty() {
                    doubled.push(copy.clone());
                }
            }
        }
    }
    assert_eq!(doubled, Vec::<String>::new());
}

/// Texts that were typed into each other and died together. The page puts back what it shows: each text
/// with the others in the middle of it, as one piece.
fn woven_game(seed: u64, letters: u64) -> usize {
    let random = seed * 0x9E37_79B9;
    let mut game = Game { random, clock: 1 };
    // Everything that the page shows, as (letter, text that it is from).
    let mut shown: Vec<Vec<(char, usize)>> = Vec::new();
    let mut lost = Vec::new();
    for text in 0..2 + game.below(5) {
        let len = [1, 1, 2, 4, 9, 17][usize::try_from(game.below(6)).unwrap()];
        let clock = game.clock;
        game.clock += len;
        let new: String = (0..len)
            .map(|_| char::from(b'a' + u8::try_from(game.below(letters)).unwrap()))
            .collect();
        let row = new
            .chars()
            .map(|letter| (letter, usize::try_from(text).unwrap()));
        if shown.is_empty() || game.below(4) == 0 {
            shown.push(row.collect());
        } else {
            let block = usize::try_from(game.below(shown.len() as u64)).unwrap();
            let at = usize::try_from(game.below(shown[block].len() as u64 + 1)).unwrap();
            shown[block].splice(at..at, row);
        }
        lost.push((clock, new));
    }
    let mut added = Vec::new();
    let new = usize::try_from(game.below(lost.len() as u64)).unwrap();
    added.extend(lost[new..].iter().cloned());
    for row in &shown {
        let copy: String = row.iter().map(|(letter, _)| letter).collect();
        let len = copy.len() as u64;
        added.push((game.clock + 5, copy));
        game.clock += len + 9;
    }
    let texts: Vec<_> = lost
        .iter()
        .map(|(clock, text)| unseen(&[(*clock, text)]))
        .collect();
    let claims: Vec<_> = lost
        .iter()
        .map(|(clock, text)| (*clock, text.len() as u64))
        .collect();
    let added: Vec<_> = added
        .iter()
        .map(|(clock, text)| (*clock, text.as_str()))
        .collect();
    usize::from(!left(&texts, &claims, &added).concat().is_empty())
}

#[test]
fn texts_that_were_typed_into_each_other_are_found() {
    // Of few letters, one text can fit into two places, and somebody else's goes there first. Then it
    // is on the page twice.
    for (letters, most) in [(26, 0), (4, 20)] {
        let doubled: usize = (1..20_000).map(|seed| woven_game(seed, letters)).sum();
        assert!(doubled <= most, "{letters} letters: {doubled}");
    }
}

/// Every letter could be the beginning of every text.
#[test]
fn a_crafted_weave_costs_little() {
    let many: Vec<_> = (0..1_000)
        .map(|at| (1 + 40 * at, "a".repeat(30) + "b"))
        .collect();
    let texts: Vec<_> = many
        .iter()
        .map(|(clock, text)| unseen(&[(*clock, text)]))
        .collect();
    let claims: Vec<_> = many.iter().map(|(clock, _)| (*clock, 31)).collect();
    let page = "a".repeat(100_000);
    assert_eq!(
        left(&texts, &claims, &[(100_000, &page)]).concat().len(),
        31_000
    );
    let rescue = Rescue::new(
        claims
            .iter()
            .map(|(clock, len)| *clock..clock + len)
            .collect(),
    );
    let (_, steps) = arrived(&rescue.unwrap(), &added(&[(100_000, &page)]), &texts);
    assert!((1 << 20..=MOST_STEPS).contains(&steps), "{steps}");
}

/// Five hundred, after their author has typed a letter into each: a claim has no more ranges than that.
#[test]
fn five_hundred_paragraphs_with_a_letter_more_are_found() {
    let mut game = Game {
        random: 7,
        clock: 1,
    };
    let (mut lost, mut copies) = (Vec::new(), Vec::new());
    for _ in 0..500 {
        let len = 50 + game.below(300);
        let text: String = (0..len)
            .map(|_| char::from(b'a' + u8::try_from(game.below(20)).unwrap()))
            .collect();
        let at = usize::try_from(game.below(len)).unwrap();
        lost.push((game.clock, text.clone()));
        copies.push(format!("{}e{}", &text[..at], &text[at..]));
        game.clock += len;
    }
    let late: Vec<_> = (0..500)
        .map(|at| (game.clock + at, "e".to_owned()))
        .collect();
    lost.extend(late);
    game.clock += 500;
    let mut added = Vec::new();
    for copy in &copies {
        added.push((game.clock + 5, copy.as_str()));
        game.clock += copy.len() as u64 + 9;
    }
    let texts: Vec<_> = lost
        .iter()
        .map(|(clock, text)| unseen(&[(*clock, text)]))
        .collect();
    let claims: Vec<_> = lost
        .iter()
        .map(|(clock, text)| (*clock, text.len() as u64))
        .collect();
    assert_eq!(left(&texts, &claims, &added).concat(), "");
}

/// Somebody types a letter into a sentence. Both die unseen, and before their page has put them back, somebody
/// else deletes a word of the sentence on purpose. The page puts back what it saw, with that word, and names all.
#[test]
fn a_letter_beside_a_sentence_that_has_lost_a_word_since_doubles_nothing() {
    // "w5;w3;w1;" was under 11..20. Of "w3;" there is no note any more.
    let claims = [(21, 1), (11, 9)];
    let (first, last, letter) = ((11, "w5;"), (17, "w1;"), (21, "1"));
    let mut doubled = Vec::new();
    for (note, copy) in [
        ([letter, first, last], "1w5;w3;w1;"),
        ([first, letter, last], "w5;1w3;w1;"),
        ([first, letter, last], "w5;w3;1w1;"),
        ([first, last, letter], "w5;w3;w1;1"),
    ] {
        let left = left(&[unseen(&note)], &claims, &[(23, copy)]);
        doubled.push((copy, left));
    }
    doubled.retain(|(_, left)| left != &[""]);
    assert_eq!(doubled, []);
}

/// The same with every letter at every place, and every stretch deleted since.
#[test]
fn a_letter_in_a_sentence_that_has_lost_letters_since_doubles_nothing() {
    let sentence = "the letter e here";
    let mut doubled = Vec::new();
    for at in 0..=sentence.len() {
        for letter in "abehlrt ".chars() {
            let letter = letter.to_string();
            let copy = format!("{}{letter}{}", &sentence[..at], &sentence[at..]);
            for gone in
                (0..sentence.len()).flat_map(|from| (1..5).map(move |many| from..from + many))
            {
                if gone.end > sentence.len() {
                    continue;
                }
                let before = (1, &sentence[..gone.start]);
                let after = (1 + gone.end as u64, &sentence[gone.end..]);
                let texts = [unseen(&[before, after]), unseen(&[(50, &letter)])];
                let claims = [(1, sentence.len() as u64), (50, 1)];
                if !left(&texts, &claims, &[(60, &copy)]).concat().is_empty() {
                    doubled.push((copy.clone(), gone));
                }
            }
        }
    }
    assert_eq!(doubled.len(), 0, "{:?}", &doubled[..doubled.len().min(12)]);
}
