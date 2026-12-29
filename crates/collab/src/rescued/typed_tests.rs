//! What somebody types while their page puts a text back is no part of that text.

use zettel_doc::engine::Remains;

use super::arrived;
use super::tests::{left, rescue, unseen, written};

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

/// Somebody has typed "1" and then "w2;" in front of it, and both have died unseen. Their page names both
/// and sends "w2". Their twelfth word comes in the same update: "w12;". That is no "w2;" with the "1" in it.
/// The note has the letter behind the word, so the word is not there.
#[test]
fn a_new_word_is_no_lost_one_with_a_lost_letter_in_it() {
    let texts = [unseen(&[(1, "w2;"), (0, "1")])];
    let claims = [(1, 3), (0, 1)];
    let left = left(&texts, &claims, &[(6, "w2"), (9, "w12;")]);
    assert!(left.concat().contains("w2;"), "{left:?}");
}

/// The same when the letter came for a block that was gone already. It has a note of its own then, and no
/// note says that it stood in the word.
#[test]
fn a_new_word_is_no_lost_one_with_a_letter_in_it_that_came_too_late() {
    let texts = [unseen(&[(1, "w2;")]), unseen(&[(4, "1")])];
    let claims = [(1, 3), (4, 1)];
    let left = left(&texts, &claims, &[(6, "w2"), (9, "w12;")]);
    assert!(left.concat().contains("w2;"), "{left:?}");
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

/// A page names a text and sends this, with letters named of which there is no note.
#[derive(Debug)]
struct Case {
    text: &'static str,
    without_note: u64,
    page: Vec<Writing>,
}

impl Case {
    /// A text with a stretch cut out of it, or all of it, and a new word that is typed in the same update:
    /// every stretch, every word of the same letters, every place.
    fn all_of(text: &'static str) -> Vec<Self> {
        let cuts = (0..text.len()).flat_map(|from| (from + 1..=text.len()).map(move |to| from..to));
        let mut cases = Vec::new();
        for cut in std::iter::once(0..0).chain(cuts) {
            let sent = format!("{}{}", &text[..cut.start], &text[cut.end..]);
            let mut new = new_words(text);
            new.push(text[cut].to_owned());
            new.retain(|new| !new.is_empty());
            let pages = new.iter().flat_map(|new| pages(&sent, new));
            cases.extend(pages.flat_map(|page| {
                (0..4).map(move |without_note| Self {
                    text,
                    without_note,
                    page: page.clone(),
                })
            }));
        }
        cases
    }

    /// Whether the update has written the text in one go.
    fn is_there(&self) -> bool {
        self.page.iter().any(|writing| {
            let letters: String = writing.iter().map(|(_, text)| text.as_str()).collect();
            letters.contains(self.text)
        })
    }

    fn has_arrived(&self) -> bool {
        let claims = [(10, self.text.len() as u64), (30, self.without_note)];
        let claims = &claims[..if self.without_note == 0 { 1 } else { 2 }];
        let page: Vec<_> = self.page.iter().map(Vec::as_slice).collect();
        let note = Remains::new(unseen(&[(10, self.text)]));
        let (clocks, _) = arrived(&rescue(claims), &written(&page), &[&note]);
        !clocks.is_empty()
    }
}

/// A page names a text and sends a part of it, or all of it, and its person types a new word in the same
/// update. The text is there if the update has written it in one go, and never else: a letter taken for it
/// wrongly is lost, and a text that is not seen is on the page twice.
#[test]
fn only_what_was_written_in_one_go_is_a_text_whatever_is_typed_beside_it() {
    let texts = ["w2;", "abab", "hello"];
    let cases: Vec<_> = texts.into_iter().flat_map(Case::all_of).collect();
    assert!(cases.len() > 15_000, "{}", cases.len());
    let wrong = |has_arrived: bool| {
        let wrong = cases.iter();
        let wrong: Vec<_> = wrong
            .filter(|case| case.has_arrived() == has_arrived && case.is_there() != has_arrived)
            .collect();
        let letters: usize = wrong.iter().map(|case| case.text.len()).sum();
        (letters, format!("{}, as {:?}", wrong.len(), wrong.first()))
    };
    let ((lost, lost_in), (doubled, doubled_in)) = (wrong(true), wrong(false));
    let cases = cases.len();
    assert_eq!(
        (lost, doubled),
        (0, 0),
        "of {cases}: lost in {lost_in}, twice in {doubled_in}"
    );
}
