use std::collections::HashMap;

use time::OffsetDateTime;
use zettel_api::{AccessListId, PageId, SpaceId, UserId};
use zettel_index::{Asker, Comments, Filters, Index, People, ReadableLists, Version};
use zettel_text::BlockKind;

use super::*;

/// What is marked in a title and a text by the first step of a search that finds the page.
fn marked(
    query: &str,
    typing: Typing,
    title: &str,
    text: &str,
) -> (Vec<String>, Option<Vec<String>>) {
    let index = Index::in_memory().unwrap();
    let (page, list) = (PageId::generate(), AccessListId::generate());
    let now = OffsetDateTime::now_utc();
    let body = [Block {
        kind: BlockKind::Text,
        text,
    }];
    let mut writer = index.writer().unwrap();
    writer
        .put(&zettel_index::Page {
            id: page,
            version: Version(page.0),
            list,
            space: SpaceId::generate(),
            author: None,
            parent: None,
            tags: &[],
            edited: now.into(),
            created: now.into(),
            title,
            names: &[],
            body: &body,
            comments: &[],
            comments_given: zettel_index::Coverage::Whole,
        })
        .unwrap();
    writer.commit().unwrap();
    let view = index
        .view(
            &ReadableLists::new([list], Comments::Told),
            People::default(),
        )
        .unwrap();
    let asker = Asker {
        user: UserId::generate(),
        now: now.into(),
        own: HashMap::new(),
    };
    let mut search = view
        .search(query, typing, &Filters::default(), &asker)
        .unwrap();
    let texts = |segments: Vec<Segment>| {
        let marked = segments
            .into_iter()
            .filter(|it| it.emphasis == Emphasis::Highlighted);
        marked.map(|segment| segment.text).collect::<Vec<_>>()
    };
    while let Some(step) = search.next(0).unwrap() {
        if search
            .find(&step)
            .unwrap()
            .next_candidates()
            .unwrap()
            .is_empty()
        {
            continue;
        }
        let marks = Marks::of_step(&step, query, typing);
        let snippet = marks.snippet(&body).map(|snippet| texts(snippet.segments));
        return (texts(marks.title(title)), snippet);
    }
    panic!("{query} finds nothing");
}

#[test]
fn whatever_stands_for_a_typed_word_is_marked() {
    let (open, done) = (Typing::InProgress, Typing::Finished);
    for (query, typing, title, text, in_title, in_text) in [
        (
            "soup",
            done,
            "Pea soup",
            "Soups of the day",
            vec!["soup"],
            Some(vec!["Soups"]),
        ),
        ("so", open, "Pea soup", "salt", vec!["soup"], None),
        // As a title, whole. In the text each word.
        (
            "pea soup",
            done,
            "Pea soup",
            "soup with a pea",
            vec!["Pea soup"],
            Some(vec!["soup", "pea"]),
        ),
        // Another spelling, words in one, and one word in two.
        (
            "secretery",
            done,
            "Who",
            "the secretary",
            vec![],
            Some(vec!["secretary"]),
        ),
        (
            "wi fi",
            done,
            "Network",
            "the wifi password",
            vec![],
            Some(vec!["wifi"]),
        ),
        (
            "wifi",
            done,
            "Network",
            "the wi-fi password",
            vec![],
            Some(vec!["wi-fi"]),
        ),
        // Dates and numbers written in another way.
        (
            "24 december 2026",
            done,
            "Trip",
            "until 2026-12-24 or so",
            vec![],
            Some(vec!["2026-12-24"]),
        ),
        (
            "18000",
            done,
            "Rent",
            "18,000 a year",
            vec![],
            Some(vec!["18,000"]),
        ),
        (
            "plaetzchen",
            done,
            "Plätzchen",
            "Butter",
            vec!["Plätzchen"],
            None,
        ),
        // Another keyboard layout.
        (
            "кщфвьфз",
            done,
            "Roadmap",
            "the roadmap",
            vec!["Roadmap"],
            Some(vec!["roadmap"]),
        ),
        // What is excluded is no word to mark.
        (
            "soup -salt",
            done,
            "Soup",
            "with pepper",
            vec!["Soup"],
            None,
        ),
        (
            "\"pea soup\"",
            done,
            "Menu",
            "a pea soup",
            vec![],
            Some(vec!["pea soup"]),
        ),
        ("soup lighthouse", done, "Soup", "", vec!["Soup"], None),
    ] {
        let found = marked(query, typing, title, text);
        let strings = |words: Vec<&str>| words.into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(found, (strings(in_title), in_text.map(strings)), "{query}");
    }
}

#[test]
fn a_list_without_words_marks_nothing() {
    let marks = Marks::none();
    assert_eq!(marks.title(""), []);
    let [title] = marks.title("Soup").try_into().unwrap();
    assert_eq!(
        (title.text.as_str(), title.emphasis),
        ("Soup", Emphasis::Plain)
    );
    assert_eq!(marks.snippet(&[]), None);
}
