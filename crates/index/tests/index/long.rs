//! Pages with a long text, on which a common word stands everywhere.

use zettel_find::{TermSet, Typing};
use zettel_index::{Candidate, People};

use crate::finding::number;
use crate::support::{Sheet, asker, index, lists};

/// A page of so many lines with the word "table" in each, and something else at the end.
fn long(number: u32, end: &str) -> Sheet {
    with_lines(number, end, |line| {
        format!("table {line} stands beside that of row {line}")
    })
}

fn with_lines(number: u32, end: &str, line: impl Fn(u32) -> String) -> Sheet {
    let lines = (0..400).flat_map(|number| [String::new(), line(number)]);
    let mut blocks: Vec<String> = lines.collect();
    blocks.extend([String::new(), end.to_owned()]);
    Sheet {
        blocks,
        ..Sheet::new(number, "Everything")
    }
}

/// The first page that has all of a text, with what is known of it.
fn first(sheets: &[Sheet], text: &str) -> Candidate {
    let index = index(sheets, 1);
    let view = index.view(&lists([0]), People::default()).unwrap();
    let (filters, asker) = (zettel_index::Filters::default(), asker(0));
    let mut search = view
        .search(text, Typing::Finished, &filters, &asker)
        .unwrap();
    while let Some(step) = search.next(0).unwrap() {
        let mut found = search.find(&step).unwrap();
        if let Some(first) = found.next_candidates().unwrap().into_iter().next() {
            return first;
        }
    }
    panic!("{text} finds nothing");
}

fn passage(candidate: &Candidate) -> TermSet {
    candidate.body.as_ref().unwrap().passage
}

/// However often a common word stands before that: around the rare one it is seen.
#[test]
fn a_common_word_is_seen_beside_a_rare_one_far_down() {
    let sheets = [
        long(0, "the walnut table came from an auction"),
        long(1, "nothing"),
    ];
    let found = first(&sheets, "walnut table");
    assert_eq!((number(found.page), passage(&found).len()), (0, 2));
    assert!(found.body.unwrap().nearness.get() > 0.9);
}

/// What a page is called stands at its top. It says nothing about where in the text its words are together.
#[test]
fn the_title_does_not_say_where_to_look() {
    let page = Sheet {
        title: "Kestrel".to_owned(),
        ..long(0, "the walnut table came from an auction")
    };
    let tagged = Sheet {
        tags: vec![0],
        ..long(0, "the walnut table came from an auction")
    };
    let sheets = [page, long(1, "a table of walnut"), long(2, "walnut")];
    assert_eq!(passage(&first(&sheets, "kestrel walnut table")).len(), 2);
    assert_eq!(passage(&first(&[tagged], "mara walnut table")).len(), 3);
}

/// Which word is rare is a matter of the page: one that few pages have can stand on this one in every line.
#[test]
fn the_word_that_the_page_has_least_often_says_where_to_look() {
    let log = |end: &str| {
        with_lines(0, end, |line| {
            format!("kestrel {line} was seen, feeding {line}")
        })
    };
    let mut sheets = vec![log("the kestrel feeding schedule is on the door")];
    for number in 1..20 {
        let title = format!("Schedule {number}");
        sheets.push(Sheet::new(number, &title));
    }
    let found = first(&sheets, "kestrel schedule");
    assert_eq!((number(found.page), passage(&found).len()), (0, 2));
    // Both of them more often than places are looked at, and beside each other only here.
    let apart = |line| {
        let word = if line < 200 { "kestrel" } else { "schedule" };
        let words = ["and", "nothing", "more"].repeat(40).join(" ");
        format!("{word} {word} {words}")
    };
    let ends = "the schedule for every kestrel";
    let found = first(&[with_lines(0, ends, apart)], "kestrel schedule");
    assert_eq!(passage(&found).len(), 2);
}

/// Every word of it is common, and stands on the page hundreds of times before.
#[test]
fn a_sentence_that_was_pasted_is_one_passage() {
    let sentence = "table beside row stands that of table beside row";
    let found = first(&[long(0, sentence), long(1, "nothing")], sentence);
    assert_eq!(number(found.page), 0);
    let words = ["table", "beside", "row", "stands"].len();
    assert!(passage(&found).len() >= u32::try_from(words).unwrap());
    assert!(!found.body.unwrap().verbatim.is_none());
}

/// A sentence that is longer than a passage is one all the same.
#[test]
fn a_long_paragraph_that_was_pasted_is_one_passage() {
    let rare = |number: u32| format!("filler {number}");
    let mut words: Vec<String> = (0..70).map(rare).collect();
    words.insert(0, "walnut".to_owned());
    words.push("chestnut".to_owned());
    let paragraph = words.join(" ");
    let found = first(&[long(0, &paragraph)], &paragraph);
    let together = passage(&found);
    // The rarest words count, and they stand at both ends of it.
    assert!(together.len() >= 16, "{together:?}");
}

/// A tag and a comment are about the page, wherever its text goes on.
#[test]
fn a_tag_and_a_comment_belong_to_every_passage() {
    let tagged = Sheet {
        // It is called "mara".
        tags: vec![0],
        ..long(0, "the walnut came from an auction")
    };
    assert_eq!(passage(&first(&[tagged], "walnut mara")).len(), 2);
    let said = Sheet {
        comments: vec!["ask the carpenter first".to_owned()],
        ..long(0, "the walnut came from an auction")
    };
    assert_eq!(passage(&first(&[said], "walnut carpenter")).len(), 2);
}

/// Two letters behind a dash are left out, but where a page has just that: then it is the option of a command.
#[test]
fn two_letters_are_an_option_only_behind_the_word_that_a_page_has_before_it() {
    let says = |number, title, text: &str| Sheet {
        blocks: vec![String::new(), text.to_owned()],
        ..Sheet::new(number, title)
    };
    let sheets = [
        says(
            0,
            "Containers",
            "docker run -it opens a shell, and it is slow",
        ),
        says(1, "Hosting", "Prices for a year"),
        says(
            2,
            "Hosting for Go",
            "Prices for a year, and docker run it is",
        ),
    ];
    let index = index(&sheets, 1);
    let view = index.view(&lists([0]), People::default()).unwrap();
    let excluded = |text: &str| {
        let filters = zettel_index::Filters::default();
        let search = view
            .search(text, Typing::Finished, &filters, &asker(0))
            .unwrap();
        search.steps().terms().unwrap().excluded.len()
    };
    assert_eq!(excluded("docker run -it"), 0);
    assert_eq!(excluded("hosting -go"), 1);
    // Some page has the option, and not behind this word.
    assert_eq!(excluded("hosting rules -it"), 1);
    assert_eq!(excluded("-it docker"), 1);
    // One letter always is one.
    assert_eq!(excluded("docker -d"), 0);
}
