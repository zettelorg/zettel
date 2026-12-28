//! What somebody types while their page puts a text back is no part of that text.

use zettel_doc::engine::{AddedText, UnseenText};

use super::arrived;
use super::tests::{left, unseen};
use crate::frames::Rescue;

/// "1w2;" has died unseen, and "w1;" before it, which somebody has deleted on purpose since: there is no
/// note of that any more. The page names all of it and sends "1w2", and its person types "w3;" in front of
/// that. The ";" is theirs, and three letters without a note make no word of the two.
#[test]
fn a_new_word_completes_no_lost_one_of_which_a_part_has_arrived() {
    let texts = [unseen(&[(9, "1"), (6, "w2;")])];
    let claims = [(2, 3), (6, 3), (9, 1)];
    let page = [(12, "1w2"), (16, "w3;")];
    assert_eq!(left(&texts, &claims, &page), ["w2;"]);
}

/// What an update writes in one go: strings of which each stands directly behind the one before.
type Writing = Vec<(u64, String)>;

/// What a page can send when it puts `sent` back and its person types `new` in the same update: somewhere
/// else before that or after it, in the middle of what was put back, and directly behind it.
fn pages(sent: &str, new: &str) -> Vec<Vec<Writing>> {
    let one = |clock: u64, text: &str| vec![(clock, text.to_owned())];
    if sent.is_empty() {
        return vec![vec![one(60, new)]];
    }
    let mut pages = vec![
        vec![one(50, sent), one(60, new)],
        vec![one(40, new), one(50, sent)],
        vec![one(50, &format!("{sent}{new}"))],
        vec![vec![
            (50, sent.to_owned()),
            (50 + sent.len() as u64, new.to_owned()),
        ]],
    ];
    // A letter typed into a string cuts it in two for whoever reads the update.
    for at in 1..sent.len() {
        let cut = vec![
            (50, sent[..at].to_owned()),
            (50 + at as u64, sent[at..].to_owned()),
        ];
        pages.push(vec![cut, one(60, new)]);
    }
    pages
}

/// Words of one letter or two, of the letters of a text and one that is in none.
fn new_words(text: &str) -> Vec<String> {
    let mut letters: Vec<char> = text.chars().chain(['-']).collect();
    letters.sort_unstable();
    letters.dedup();
    let one = letters.iter().map(|letter| letter.to_string());
    let two = letters.iter().flat_map(|first| {
        let second = letters.iter();
        second.map(move |second| format!("{first}{second}"))
    });
    one.chain(two).collect()
}

fn has_arrived(text: &UnseenText, claims: &[(u64, u64)], page: &[Writing]) -> bool {
    let claims = claims.iter().map(|(clock, length)| *clock..clock + length);
    let rescue = Rescue::new(claims.collect()).unwrap();
    let part = |(clock, text): &(u64, String)| AddedText {
        clock: *clock,
        text: text.clone(),
    };
    let added: Vec<_> = page.iter().flatten().map(part).collect();
    let (clocks, _) = arrived(&rescue, &added, std::slice::from_ref(text));
    !clocks.is_empty()
}

/// A page names a text and sends it with a stretch cut out of it, or all of it, and its person types a new
/// word in the same update: every stretch, every word of the same letters, every place. The page may also
/// have named letters of which there is no note. The text is there if the update has written it in one go,
/// and never else: a letter taken for it wrongly is lost, and a text that is not seen is on the page twice.
#[test]
fn only_what_was_written_in_one_go_is_a_text_whatever_is_typed_beside_it() {
    let (mut cases, mut lost, mut doubled) = (0, Vec::new(), Vec::new());
    for text in ["w2;", "abab", "hello"] {
        let all = 0..text.len();
        let cuts = all
            .clone()
            .flat_map(|from| (from + 1..=text.len()).map(move |to| from..to));
        let whole = [0..0];
        let note = unseen(&[(10, text)]);
        for cut in whole.into_iter().chain(cuts) {
            let sent = format!("{}{}", &text[..cut.start], &text[cut.end..]);
            let mut new = new_words(text);
            new.push(text[cut.clone()].to_owned());
            new.retain(|new| !new.is_empty());
            for (new, without_note) in new
                .iter()
                .flat_map(|new| (0..4).map(move |many| (new, many)))
            {
                let claims = [(10, text.len() as u64), (30, without_note)];
                let claims = &claims[..if without_note == 0 { 1 } else { 2 }];
                for page in pages(&sent, new) {
                    cases += 1;
                    let reads = |writing: &Writing| {
                        let letters: String =
                            writing.iter().map(|(_, text)| text.as_str()).collect();
                        letters.contains(text)
                    };
                    let is_there = page.iter().any(reads);
                    let case = || (text, sent.clone(), new.clone(), without_note, page.clone());
                    match (has_arrived(&note, claims, &page), is_there) {
                        (true, false) => lost.push(case()),
                        (false, true) => doubled.push(case()),
                        (true, true) | (false, false) => {}
                    }
                }
            }
        }
    }
    assert!(cases > 15_000, "{cases}");
    let letters = |cases: &[(&str, String, String, u64, Vec<Writing>)]| -> usize {
        cases.iter().map(|(text, ..)| text.len()).sum()
    };
    let some = |cases: &[(&str, String, String, u64, Vec<Writing>)]| {
        format!("{:?}", &cases[..cases.len().min(6)])
    };
    let found = (letters(&lost), letters(&doubled));
    let some = format!(
        "lost in {}: {}, twice in {}: {}",
        lost.len(),
        some(&lost),
        doubled.len(),
        some(&doubled)
    );
    assert_eq!(found, (0, 0), "of {cases}, {some}");
}
