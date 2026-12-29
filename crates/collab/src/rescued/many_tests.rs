//! Many texts at once, and what a claim costs.

use zettel_doc::engine::{Remains, UnseenText};

use super::tests::{added, left, named, read, rescue, typed_into, unseen};
use super::{MOST_STEPS, arrived};

/// Every place on the page looks right for a long time. The steps end that, and then nothing is found.
#[test]
fn a_crafted_claim_costs_little() {
    let wanted = format!("{}b", "a".repeat(2_000));
    let note = Remains::new(unseen(&[(1, &wanted)]));
    let page = added(&[(5_000, &"a".repeat(100_000))]);
    let (clocks, steps) = arrived(&rescue(&[(1, 2_001)]), &page, &[&note]);
    assert_eq!(clocks, []);
    assert!(steps > MOST_STEPS / 2 && steps <= MOST_STEPS, "{steps}");
}

/// Texts of one letter that were each lost again after they were put back, and what the page adds: the copy
/// of each is the next one, and only the last copy is still on the page.
fn lost_again(many: u64) -> (Vec<UnseenText>, Vec<(u64, &'static str)>) {
    let texts = (1..=many).map(|clock| unseen(&[(clock, "a")]));
    let copies = (2..=many + 1).map(|clock| (clock, "a"));
    (texts.collect(), copies.collect())
}

/// A copy that was lost again is proof only when its own copy is found, so each look at such a claim finds
/// one text. Every place costs a step, also one whose letter is no proof yet. Without that, a claim would be
/// read as often as it has texts.
#[test]
fn a_claim_whose_texts_are_found_one_at_a_time_costs_little() {
    let (texts, copies) = lost_again(50);
    assert_eq!(left(&texts, &[(1, 50)], &copies).concat(), "");

    let (texts, copies) = lost_again(6_000);
    let notes: Vec<_> = texts.into_iter().map(Remains::new).collect();
    let notes: Vec<_> = notes.iter().collect();
    let (clocks, steps) = arrived(&rescue(&[(1, 6_000)]), &added(&copies), &notes);
    assert_eq!(steps, MOST_STEPS);
    assert!(clocks.len() < 6_000, "{}", clocks.len());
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

/// Texts that were typed into each other, each for a block that was gone already. The page puts back what
/// it shows: each text with the others in the middle of it, as one piece. Returns whether a letter of them
/// is left.
fn woven_game(seed: u64, letters: u64) -> bool {
    let random = seed * 0x9E37_79B9;
    let mut game = Game { random, clock: 1 };
    // Everything that the page shows, each letter with its clock.
    let mut shown: Vec<Vec<(u64, String)>> = Vec::new();
    let mut lost = Vec::new();
    for _ in 0..2 + game.below(5) {
        let len = [1, 1, 2, 4, 9, 17][usize::try_from(game.below(6)).unwrap()];
        let clock = game.clock;
        game.clock += len;
        let letter = |_| char::from(b'a' + u8::try_from(game.below(letters)).unwrap());
        let new: String = (0..len).map(letter).collect();
        let row = (clock..).zip(new.chars().map(String::from));
        if shown.is_empty() || game.below(4) == 0 {
            shown.push(row.collect());
        } else {
            let block = usize::try_from(game.below(shown.len() as u64)).unwrap();
            let at = usize::try_from(game.below(shown[block].len() as u64 + 1)).unwrap();
            shown[block].splice(at..at, row);
        }
        lost.push((clock, new));
    }
    // Some of them come in the same update, for the block that is gone.
    let new = usize::try_from(game.below(lost.len() as u64)).unwrap();
    let mut page = lost[new..].to_vec();
    for row in &shown {
        page.push((game.clock + 5, read(row)));
        game.clock += row.len() as u64 + 9;
    }
    let texts: Vec<_> = lost.iter().map(std::slice::from_ref).map(unseen).collect();
    // An editor names what reads in one go and was typed in one go.
    let claims: Vec<_> = shown
        .iter()
        .flat_map(|row| named(&in_one_go(row)))
        .collect();
    let page: Vec<_> = page.iter().map(|(clock, text)| (*clock, &**text)).collect();
    !left(&texts, &claims, &page).concat().is_empty()
}

/// The letters of a block, joined where one was typed directly after the one before it.
fn in_one_go(row: &[(u64, String)]) -> Vec<(u64, String)> {
    let mut stretches: Vec<(u64, String)> = Vec::new();
    for (clock, letter) in row {
        match stretches.last_mut() {
            Some((first, text)) if *first + text.len() as u64 == *clock => text.push_str(letter),
            Some(_) | None => stretches.push((*clock, letter.clone())),
        }
    }
    stretches
}

/// With four letters only, most texts could stand at many places.
#[test]
fn texts_that_were_typed_into_each_other_are_found() {
    for letters in [26, 4] {
        let doubled = (1..20_000).filter(|seed| woven_game(*seed, letters));
        assert_eq!(doubled.count(), 0, "{letters} letters");
    }
}

/// Every letter could be the beginning of every text.
#[test]
fn a_claim_of_which_every_letter_could_begin_every_text_costs_little() {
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
    let notes: Vec<_> = texts.into_iter().map(Remains::new).collect();
    let notes: Vec<_> = notes.iter().collect();
    let (_, steps) = arrived(&rescue(&claims), &added(&[(100_000, &page)]), &notes);
    assert!((1 << 20..=MOST_STEPS).contains(&steps), "{steps}");
}

/// As many paragraphs as a claim can name after their author has typed a letter into each: three ranges
/// for one.
#[test]
fn paragraphs_with_a_letter_more_are_found() {
    let mut game = Game {
        random: 7,
        clock: 1,
    };
    let (mut texts, mut claims, mut copies) = (Vec::new(), Vec::new(), Vec::new());
    for letter in 0..340 {
        let len = 50 + game.below(300);
        let random = |_| char::from(b'a' + u8::try_from(game.below(20)).unwrap());
        let text: String = (0..len).map(random).collect();
        let at = usize::try_from(game.below(len)).unwrap();
        let parts = typed_into((game.clock, &text), at, (1_000_000 + letter, "e"));
        texts.push(unseen(&[(game.clock, &text)]));
        texts.push(unseen(&[(1_000_000 + letter, "e")]));
        claims.extend(named(&parts));
        copies.push((2_000_000 + game.clock, read(&parts)));
        game.clock += len;
    }
    assert!(claims.len() > 1_000, "{}", claims.len());
    let page: Vec<_> = copies
        .iter()
        .map(|(clock, copy)| (*clock, &**copy))
        .collect();
    assert_eq!(left(&texts, &claims, &page).concat(), "");
}
