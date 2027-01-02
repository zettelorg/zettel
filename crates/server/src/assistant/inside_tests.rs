use std::path::{Path, PathBuf};

use proptest::prelude::*;
use serde_json::json;

use super::super::look::{Fits, LEAST_TEXT, fits};
use super::*;

const PAGE: &str = "0190a8a0-0000-7000-8000-000000000001";

fn page(markdown: &str) -> Read<MarkdownBody> {
    let body = json!({
        "id": PAGE, "title": "Rent", "icon": null, "state": "live", "parent_page_id": null, "space_id": null,
        "in_space_id": null, "detached": false, "path": [], "url": "", "tags": [],
        "edited_at": "2026-12-25T15:00:00.000000Z", "subpages": { "count": 0, "pages": [] },
        "version": "0".repeat(64), "markdown": markdown, "part": 1, "parts": 1, "loses": [],
    });
    Read(serde_json::from_value::<MarkdownBody>(body).unwrap())
}

fn cut(markdown: &str) -> Vec<(String, Option<PageId>)> {
    let read = page(markdown);
    let pieces = read.pieces(0).into_iter();
    let pieces = pieces.map(|piece| {
        // Whoever reads on from there gets the same from there on.
        assert_eq!(read.pieces(piece.at)[0], piece);
        (piece.text.to_owned(), piece.page.map(ReadPage::id))
    });
    pieces.collect()
}

#[test]
fn a_text_is_cut_where_it_links_to_a_page_and_nowhere_else() {
    let page = Some(PageId(Uuid::try_parse(PAGE).unwrap()));
    let piece = |text: &str| (text.to_owned(), None);
    assert_eq!(cut("No link."), [piece("No link.")]);
    let text = format!(
        "See [Plan](zettel:page/{PAGE}), [a](https://example.org) and [b](zettel:page/{PAGE})"
    );
    let before = ("See [Plan]".to_owned(), page);
    let between = (", [a](https://example.org) and [b]".to_owned(), page);
    assert_eq!(cut(&text), [before, between, piece("")]);
    for odd in [
        "(zettel:page/",
        "(zettel:page/)",
        "(zettel:page/nothing) more",
        "[x](zettel:page/é",
    ] {
        assert_eq!(cut(odd), [piece(odd)]);
    }
}

/// What somebody could have written, much of it with the beginning of a link in it.
fn markdown() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        Just(format!("[x](zettel:page/{PAGE})")),
        Just(TO_A_PAGE.to_owned()),
        Just(")".to_owned()),
        ".{0,12}",
    ];
    prop::collection::vec(part, 0..12).prop_map(|parts| parts.concat())
}

proptest! {
    /// Whatever somebody has written, all of it is there again.
    #[test]
    fn nothing_of_a_text_is_lost(text in markdown()) {
        let whole = cut(&text).into_iter().map(|(before, page)| match page {
            Some(page) => format!("{before}{TO_A_PAGE}{})", page.0),
            None => before,
        });
        prop_assert_eq!(whole.collect::<String>(), text);
    }
}

fn sources(folder: &Path, found: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if !path.to_string_lossy().ends_with("_tests.rs") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let code = text.split("\nmod tests {").next().unwrap_or_default();
            found.push((path, code.to_owned()));
        }
    }
}

/// The types that say what was asked, agreed to and read hold only while nobody goes around them.
#[test]
fn there_is_one_way_to_a_provider_and_one_to_a_source() {
    let mut found = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    sources(&root, &mut found);
    assert!(found.len() > 100, "too few sources");
    for (making, only) in [
        ("Endpoint::new(", "way.rs"),
        ("Some(AiOn(()))", "way.rs"),
        ("turn.give(", "look.rs"),
        ("turn.give_aside(", "look.rs"),
    ] {
        let places = found.iter().filter(|(_, text)| text.contains(making));
        let places: Vec<_> = places.map(|(path, _)| path.file_name().unwrap()).collect();
        assert_eq!(places, [only], "{making}");
    }
}

/// A page that lacks a word and says the same is there once, where the latter would be, and with what it lacks.
#[test]
fn a_page_is_told_once_with_the_most_that_is_known() {
    let hit = |number: u8, certainty: &str, reason: Value| {
        let id = format!("0190a8a0-0000-7000-8000-00000000000{number}");
        json!({
            "id": id, "title": "Rent", "kind": "page", "parent_page_id": null, "space_id": id, "in_space_id": id,
            "detached": false, "sort_key": "a0", "other_names": [], "icon": null, "level": "edit",
            "updated_at": "2026-12-25T15:04:05Z", "edited_by": null, "is_public": false, "title_parts": [],
            "found_as": null, "path": [], "snippet": null, "reason": reason, "certainty": certainty,
            "coverage": "whole", "found_in": ["title"], "words": 1, "url": "",
        })
    };
    let as_typed = || json!({ "why": "as_typed" });
    let near = || json!({ "why": "by_meaning" });
    let respelled = || json!({ "why": "respelled" });
    let without = || json!({ "why": "without", "words": ["Anna"] });
    let answer = json!({
        "items": [
            hit(1, "complete", as_typed()),
            hit(2, "guessed", without()),
            hit(3, "guessed", without()),
            hit(5, "guessed", respelled()),
            // It has all of the words, far apart.
            hit(6, "guessed", as_typed()),
        ],
        "similar": [hit(4, "guessed", near()), hit(5, "guessed", near()), hit(3, "guessed", near())],
        "read_as": [], "query": { "ignored": [], "excluded": [], "not_found": [] },
        "complete": { "counted": "all", "pages": 1 }, "index": { "index": "ready" }, "meaning": "ready", "next": null,
    });
    let read = Read(serde_json::from_value::<SearchResponse>(answer).unwrap());
    let told: Vec<_> = read
        .hits()
        .map(|(page, hit)| {
            (
                page.id().0.as_u128() % 16,
                serde_json::to_value(&hit.reason).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (1, as_typed()),
            (5, respelled()),
            (6, as_typed()),
            (4, near()),
            (3, without()),
            (2, without())
        ]
    );
}

proptest! {
    /// Whoever reads on where a text was cut comes further each time, and to its end, however long its links are.
    #[test]
    fn a_reading_always_gets_further_than_where_it_began(
        parts in prop::collection::vec(("[aé ]{0,90}", prop::option::of("[bü ]{1,200}")), 0..6),
        room in LEAST_TEXT..160_usize,
    ) {
        let text: String = parts.iter().map(|(before, link)| match link {
            Some(words) => format!("{before}[{words}](zettel:page/{PAGE})"),
            None => before.clone(),
        }).collect();
        let read = page(&text);
        let mut from = 0;
        loop {
            let mut left = room;
            let mut cut = None;
            for (nth, piece) in read.pieces(from).into_iter().enumerate() {
                match fits(piece, nth == 0, left) {
                    Fits::Whole => left -= piece.text.len(),
                    Fits::UpTo(kept) => {
                        cut = Some(piece.at + kept);
                        break;
                    }
                    Fits::NotEvenAlone => left = left.saturating_sub(40),
                }
            }
            let Some(at) = cut else { break };
            prop_assert!(at > from, "{at} after {from}: {text}");
            from = at;
        }
    }
}
