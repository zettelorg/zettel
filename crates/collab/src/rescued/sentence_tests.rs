//! A sentence into which its author has typed a letter before they heard that it is gone.

use zettel_doc::engine::Remains;

use super::tests::{added, left_of, named, read, typed_into, unseen, without};

const SENTENCE: &str = "the letter e here";

/// The sentence with each of some letters typed into it at each place, as it reads then.
fn with_a_letter() -> impl Iterator<Item = Vec<(u64, String)>> {
    let places = (0..=SENTENCE.len()).flat_map(|at| "abehlrt ".chars().map(move |new| (at, new)));
    places.map(|(at, new)| typed_into((1, SENTENCE), at, (50, &new.to_string())))
}

/// Somebody types one letter into a sentence that is lost, before they hear of it. Their page puts back
/// what they see, in one piece, and names what stands in front of the letter, the letter, and what stands
/// behind it.
#[test]
fn a_letter_in_the_middle_of_a_sentence_doubles_nothing() {
    let mut doubled = Vec::new();
    for parts in with_a_letter() {
        let (claims, copy) = (named(&parts), read(&parts));
        let letter = parts.iter().find(|(clock, _)| *clock == 50).unwrap();
        // The letter came for a block that was gone already, or it died with the sentence.
        let late = [
            unseen(&[(1, SENTENCE)]),
            unseen(std::slice::from_ref(letter)),
        ];
        let together = [unseen(&parts)];
        let more = format!("{copy}, and more");
        let pages = [
            // The letter itself is in the same update, or was in an earlier one.
            vec![(50, &*letter.1), (60, &*copy)],
            vec![(60, &*copy)],
            // They have typed on behind it, or the same letter once more in another place.
            vec![(60, &*more)],
            vec![(60, &*copy), (90, &*letter.1)],
        ];
        for (page, texts) in pages
            .iter()
            .flat_map(|page| [(page, &late[..]), (page, &together)])
        {
            let notes: Vec<_> = texts.iter().cloned().map(Remains::new).collect();
            let left = left_of(&notes, &claims, &added(page));
            doubled.extend((!left.concat().is_empty()).then(|| (copy.clone(), left)));
        }
    }
    assert_eq!(doubled, []);
}

/// Somebody types a letter into a sentence. Both die unseen, and before their page has put them back, somebody
/// else deletes a word of the sentence on purpose. The page puts back what it saw, with that word, and names all.
#[test]
fn a_letter_beside_a_sentence_that_has_lost_a_word_since_doubles_nothing() {
    // "w5;w3;w1;" was under 11..20. The note knows that "w3;" has gone from it.
    let mut doubled = Vec::new();
    for (at, copy) in [
        (0, "1w5;w3;w1;"),
        (3, "w5;1w3;w1;"),
        (6, "w5;w3;1w1;"),
        (9, "w5;w3;w1;1"),
    ] {
        let parts = typed_into((11, "w5;w3;w1;"), at, (21, "1"));
        let note = [without(unseen(&parts), &[(14, 3)])];
        let left = left_of(&note, &named(&parts), &added(&[(23, copy)]));
        doubled.push((copy, left));
    }
    doubled.retain(|(_, left)| left != &[""]);
    assert_eq!(doubled, []);
}

/// The same with every letter at every place, and every stretch deleted since.
#[test]
fn a_letter_in_a_sentence_that_has_lost_letters_since_doubles_nothing() {
    let stretches = (0..SENTENCE.len()).flat_map(|from| (1..5).map(move |many| from..from + many));
    let stretches: Vec<_> = stretches
        .filter(|gone| gone.end <= SENTENCE.len())
        .collect();
    let mut doubled = Vec::new();
    for parts in with_a_letter() {
        let (claims, copy) = (named(&parts), read(&parts));
        let letter = parts.iter().find(|(clock, _)| *clock == 50).unwrap();
        for gone in &stretches {
            let went = (1 + gone.start as u64, gone.len() as u64);
            let notes = [
                without(unseen(&[(1, SENTENCE)]), &[went]),
                Remains::new(unseen(std::slice::from_ref(letter))),
            ];
            let left = left_of(&notes, &claims, &added(&[(60, &copy)]));
            doubled.extend((!left.concat().is_empty()).then(|| (copy.clone(), gone)));
        }
    }
    assert_eq!(doubled.len(), 0, "{:?}", &doubled[..doubled.len().min(12)]);
}
