//! What stands for a word that is written as two.

use zettel_find::{Share, Stage};
use zettel_index::Candidate;

use crate::finding::{candidates, number, view};
use crate::support::{Sheet, asker, index};

/// "holzhaus" may be `holz` and `haus`, on a page that has both. Where only one of them is, the page has
/// nothing of that word, so nothing of it stands near another word there either.
#[test]
fn half_of_a_split_word_stands_near_nothing() {
    // Each page that is found without one of the words, with what it has of the split one and how near.
    let dropped = |sheets: &[Sheet], text, split: usize| {
        let found = candidates(
            &view(&index(sheets, 1)),
            &asker(0),
            text,
            Stage::SomeMissing,
        );
        let of = |candidate: &Candidate| {
            let body = candidate.body.as_ref().unwrap();
            (number(candidate.page), body.per_term[split], body.nearness)
        };
        found.iter().map(of).collect::<Vec<_>>()
    };
    let titled = |number, title, word: &str| Sheet {
        blocks: vec![word.to_owned()],
        ..Sheet::new(number, title)
    };
    let nothing = |page| (page, None, Share::NONE);

    // The half in a text, beside the title. A newer page without any of it still comes first.
    let older = Sheet {
        edited: -1,
        ..titled(0, "книга", "holz")
    };
    let sheets = [older, titled(1, "", "haus"), titled(2, "книга", "stein")];
    let found = dropped(&sheets, "книга holzhaus \"\"", 1);
    assert_eq!(found, [nothing(2), nothing(0)]);

    // The half in a title, beside the text.
    let sheets = [titled(0, "", "holz"), titled(1, "haus", "книга")];
    assert_eq!(dropped(&sheets, "holzhaus книга", 0), [nothing(1)]);
}
