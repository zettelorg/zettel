//! Everything that a page is found by: what is on it, what it is tagged with, what people say about it, and where it is.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::json;
use zettel_api::{
    Block, BlockContent, FoundIn, HeadingLevel, IndexState, PageId, SearchCertainty, SearchCount,
    SearchHit, SearchReason, SearchResponse,
};
use zettel_test_support::fixtures::{AssistantWorld, Bodies, paragraph, words};

use super::{Library, query, shown, titles};
use crate::tenancy::{send, uri};

fn hit(answer: &SearchResponse, page: PageId) -> Result<&SearchHit> {
    let hit = answer.items.iter().find(|hit| hit.id == page);
    hit.with_context(|| format!("not found: {answer:?}"))
}

fn heading(text: &str) -> Block {
    Block::new(BlockContent::Heading {
        level: HeadingLevel::Two,
        text: words(text),
    })
}

fn finished(text: &str) -> serde_json::Value {
    json!({ "text": text })
}

#[tokio::test]
async fn a_page_is_found_by_a_tag_a_comment_and_a_heading_and_says_so() -> Result<()> {
    let library = Library::new().await?;
    let member = library.member();
    let top = library.pages.team.top();
    let page = library
        .page(top, "Coffee", &["Twelve grams for a cup."])
        .await?;
    let bodies = Bodies::new(&library.db, &library.world.a).await?;
    let blocks = [
        heading("Descaling"),
        paragraph("Twice a year, with citric acid."),
    ];
    let other = library.page(top, "The machine", &[]).await?;
    bodies.write(other, &blocks).await?;

    let at = format!("/pages/{}/threads", page.0);
    let said = json!({ "markdown": "Is the grinder a swordfish now?" });
    library.act(member, Method::POST, &at, said).await?;
    let tag = library
        .act(member, Method::POST, "/tags", json!({ "name": "Warranty" }))
        .await?;
    let tag: zettel_api::Tag = tag.json()?;
    let at = format!("/pages/{}/tags/{}", page.0, tag.id.0);
    library.act(member, Method::PUT, &at, json!(null)).await?;

    let answer = library
        .until(member, &finished("swordfish"), |answer| {
            !answer.items.is_empty()
        })
        .await?;
    let found = hit(&answer, page)?;
    assert_eq!(found.found_in, [FoundIn::Comment]);
    assert_eq!(found.certainty, SearchCertainty::Complete);
    let snippet = found.snippet.as_ref().context("the comment is not shown")?;
    assert_eq!(shown(&snippet.parts).1, ["swordfish"]);

    for text in ["warranty", "#warranty", "coffee warranty"] {
        let answer = library
            .until(member, &finished(text), |answer| !answer.items.is_empty())
            .await?;
        let found = hit(&answer, page)?;
        assert!(found.found_in.contains(&FoundIn::Tag), "{text}: {found:?}");
        assert_eq!(found.certainty, SearchCertainty::Complete, "{text}");
    }

    let answer = library.search(member, &finished("descaling")).await?;
    let found = hit(&answer, other)?;
    assert_eq!(found.found_in, [FoundIn::Heading, FoundIn::Text]);
    let answer = library.search(member, &finished("citric acid")).await?;
    let snippet = hit(&answer, other)?
        .snippet
        .as_ref()
        .context("no snippet")?;
    assert_eq!(snippet.heading.as_deref(), Some("Descaling"));

    // Another name of the tag: found by that, and no more by what it was called.
    let at = format!("/tags/{}", tag.id.0);
    library
        .act(member, Method::PATCH, &at, json!({ "name": "Guarantee" }))
        .await?;
    // Its pages are read again later. Until then whoever has renamed it is told that something may be missing, and nobody else.
    for text in ["guarantee", "warranty"] {
        let answer = library.search(member, &finished(text)).await?;
        assert_eq!(answer.index, IndexState::Building, "{text}");
        let other = library
            .search(&library.world.a.owner, &finished(text))
            .await?;
        assert_eq!(other.index, IndexState::Ready, "{text}");
    }
    library.read_again().await?;
    library
        .until(member, &finished("guarantee"), |answer| {
            titles(answer) == ["Coffee"] && answer.index == IndexState::Ready
        })
        .await?;
    library
        .until(member, &finished("warranty"), |answer| {
            answer.items.is_empty()
        })
        .await?;
    library.close().await
}

/// "Budget" below "Kitchen" answers "kitchen budget", for whoever can open both.
#[tokio::test]
async fn a_page_above_answers_for_those_who_can_read_it_and_tells_nobody_else() -> Result<()> {
    let library = Library::new().await?;
    let guest = &library.world.a.guest;
    let (member, pages) = (library.member(), &library.pages);
    // `extended` is "Notes for Gus", below "Plan", which the guest cannot open.
    let text = finished("plan notes");
    let answer = library.search(member, &text).await?;
    let found = hit(&answer, pages.extended)?;
    assert_eq!(found.certainty, SearchCertainty::Complete);
    assert_eq!(found.reason, SearchReason::AsTyped);
    assert!(found.found_in.contains(&FoundIn::PageAbove));

    let answer = library.search(guest, &text).await?;
    let found = hit(&answer, pages.extended)?;
    let words = vec!["plan".to_owned()];
    assert_eq!(found.reason, SearchReason::Without { words });
    assert!(!found.found_in.contains(&FoundIn::PageAbove));
    // The same as for a word that is nowhere at all.
    let nowhere = library.search(guest, &finished("xylotrope notes")).await?;
    let score = |answer: &SearchResponse| {
        let items = answer.items.iter();
        let items = items.map(|hit| (hit.id, hit.certainty, hit.found_in.clone()));
        items.collect::<Vec<_>>()
    };
    assert_eq!(score(&answer), score(&nowhere));
    assert_eq!(answer.query.not_found, ["plan"]);

    // Moved away from there, it has nothing of it any more.
    let at = format!("/pages/{}/move", pages.extended.0);
    let place = json!({ "space_id": pages.team.id });
    library
        .act(&library.world.a.owner, Method::POST, &at, place)
        .await?;
    library
        .until(member, &text, |answer| {
            let found = answer.items.iter().find(|hit| hit.id == pages.extended);
            found.is_none_or(|hit| !hit.found_in.contains(&FoundIn::PageAbove))
        })
        .await?;
    library.close().await
}

#[tokio::test]
async fn an_answer_says_how_the_text_was_read() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    let lines = [
        "rsync -u src dst leaves newer files alone",
        "and never asks before it does",
    ];
    let command = library.page(top, "Copying", &lines).await?;
    let soup = library.page(top, "Leek soup", &["With cream."]).await?;
    library.page(top, "Lentil soup", &["With lentils."]).await?;
    let member = library.member();

    // One letter behind a dash is an option of a command, and a word is one to leave out.
    let answer = library.search(member, &finished("rsync -u")).await?;
    assert_eq!(answer.items.first().map(|hit| hit.id), Some(command));
    assert_eq!(answer.query.excluded, [""; 0]);
    let answer = library
        .search(member, &finished("the soup -lentil"))
        .await?;
    assert_eq!(
        answer.items.iter().map(|hit| hit.id).collect::<Vec<_>>(),
        [soup]
    );
    assert_eq!(answer.query.excluded, ["lentil"]);
    assert_eq!(answer.query.ignored, ["the"]);
    assert_eq!(answer.complete, SearchCount::All { pages: 1 });

    // A line ends where the phrase goes on.
    let answer = library
        .search(member, &finished("\"files alone and never\""))
        .await?;
    assert_eq!(answer.items.first().map(|hit| hit.id), Some(command));
    assert_eq!(answer.items[0].certainty, SearchCertainty::Complete);
    // Nobody wrote it like that: the page has the words, and the answer says that it is not the phrase.
    let answer = library.search(member, &finished("\"alone files\"")).await?;
    assert_eq!(answer.query.not_found, ["alone files"]);
    assert_eq!(answer.items[0].certainty, SearchCertainty::Guessed);
    library.close().await
}

/// What people say is written by people with names, and the assistant is told of nobody.
#[tokio::test]
async fn the_assistant_finds_nothing_by_a_comment() -> Result<()> {
    let library = Library::new().await?;
    let (member, a) = (library.member(), &library.world.a);
    let assistant = AssistantWorld::create(&library.db, a).await?;
    assistant.agree(&library.db, a, member).await?;
    AssistantWorld::open(&library.db, library.pages.team.id).await?;
    let page = library
        .page(library.pages.team.top(), "Coffee", &["Soup"])
        .await?;
    let at = format!("/pages/{}/threads", page.0);
    let said = json!({ "markdown": "Is it swordfish again?" });
    library.act(member, Method::POST, &at, said).await?;
    library
        .until(member, &finished("swordfish"), |answer| {
            !answer.items.is_empty()
        })
        .await?;
    let assistant = Library {
        app: library.app.as_the_assistant(),
        ..library
    };
    let answer = assistant
        .search(assistant.member(), &finished("swordfish"))
        .await?;
    assert!(answer.items.is_empty(), "{answer:?}");
    let answer = assistant
        .search(assistant.member(), &finished("coffee"))
        .await?;
    assert_eq!(titles(&answer), ["Coffee"]);
    // Nor does it learn of the comment by what is left out, or by how a word was read.
    for text in ["coffee -swordfish", "coffee swordfihs"] {
        let answer = assistant
            .search(assistant.member(), &finished(text))
            .await?;
        assert_eq!(titles(&answer), ["Coffee"], "{text}");
        assert_eq!(answer.read_as, [], "{text}");
    }
    assistant.close().await
}

/// What people say about a page moves it nowhere for the assistant: the page is what it would be if nobody had said a word.
#[tokio::test]
async fn for_the_assistant_a_page_is_the_same_with_comments_and_without() -> Result<()> {
    let library = Library::new().await?;
    let (member, a) = (library.member(), &library.world.a);
    let world = AssistantWorld::create(&library.db, a).await?;
    world.agree(&library.db, a, member).await?;
    AssistantWorld::open(&library.db, library.pages.team.id).await?;
    let top = library.pages.team.top();
    let lines = vec!["Nothing of that is said on this line."; 60];
    let lines: Vec<&str> = ["The falcon is late."]
        .into_iter()
        .chain(lines)
        .chain(["The budget is not."])
        .collect();
    let page = library.page(top, "Plans for spring", &lines).await?;
    let assistant = library.app.as_the_assistant();
    let ask = async |text: &str| {
        let at = uri(a, "/search");
        let answer = send(&assistant, member, Method::POST, &at, finished(text)).await?;
        let answer: SearchResponse = answer.json()?;
        let hits = answer.items.into_iter();
        let hits = hits.map(|hit| (hit.id, hit.certainty, hit.snippet, hit.found_in));
        anyhow::Ok((hits.collect::<Vec<_>>(), answer.query, answer.complete))
    };
    library
        .until(member, &finished("falcon"), |answer| {
            !answer.items.is_empty()
        })
        .await?;
    let texts = ["falcon budget", "falcon is over budget", "swordfish"];
    let mut before = Vec::new();
    for text in texts {
        before.push(ask(text).await?);
    }
    let at = format!("/pages/{}/threads", page.0);
    for said in [
        "The falcon is over budget, says the swordfish.",
        "Falcon budget?",
    ] {
        let said = json!({ "markdown": said });
        library.act(member, Method::POST, &at, said).await?;
    }
    // Whoever is told of it finds the page by it.
    library
        .until(member, &finished("falcon budget"), |answer| {
            let first = answer.items.first();
            first.is_some_and(|hit| hit.certainty == SearchCertainty::Complete)
        })
        .await?;
    for (text, before) in texts.into_iter().zip(before) {
        assert_eq!(ask(text).await?, before, "{text}");
    }
    library.close().await
}

/// Pages that were made from one template are no copies, nor are those with one title and nothing else, and a page that is
/// called what was typed stays where it is.
#[tokio::test]
async fn only_pages_that_say_the_same_are_copies() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    let template = "Who was there, what was done, what is left for the next ones. Keys are in the drawer under the till, \
                    the book is beside the phone. Write the time of the last round, the state of the cold room, and \
                    every alarm with its number.";
    let first = library
        .page(top, "Night handover", &[template, "Alarm seven, twice."])
        .await?;
    let second = library
        .page(top, "Night handover", &[template, "Nothing at all."])
        .await?;
    library
        .page(
            top,
            "Keys",
            &["At night the handover of the keys is at the drawer."],
        )
        .await?;
    for _ in 0..3 {
        library
            .page(
                top,
                "Restart order",
                &["Switch, storage, then the hosts one by one."],
            )
            .await?;
    }
    let other = library
        .page(
            top,
            "Restart order of the printers",
            &["The large one first."],
        )
        .await?;
    let ask = async |text: &str| {
        let answer = library.search(library.member(), &finished(text)).await?;
        anyhow::Ok(answer.items.iter().map(|hit| hit.id).collect::<Vec<_>>())
    };
    let found = ask("handover night drawer").await?;
    let mut both = found[..2].to_vec();
    both.sort_unstable();
    assert_eq!(both, [first, second]);
    // All of them say the same, and all are what was asked for.
    let found = ask("restart order").await?;
    assert_eq!(found.iter().position(|page| *page == other), Some(3));
    // A list by date has its order from whoever asked for it.
    let mut by_date = finished("restart order");
    by_date["sort"] = json!("created_oldest");
    let answer = library.search(library.member(), &by_date).await?;
    assert_eq!(answer.items.last().map(|hit| hit.id), Some(other));
    library.close().await
}

/// Nobody knows on a later part how many came before it.
#[tokio::test]
async fn a_later_part_of_a_list_by_date_does_not_call_the_rest_all() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    for number in 0..5 {
        library
            .page(top, &format!("Heron {number}"), &["On the pond."])
            .await?;
    }
    let mut asked = finished("heron");
    asked["sort"] = json!("created_oldest");
    asked["limit"] = json!(3);
    let first = library.search(library.member(), &asked).await?;
    assert_eq!(first.items.len(), 3);
    asked["after"] = json!(first.next);
    let last = library.search(library.member(), &asked).await?;
    assert_eq!((last.items.len(), &last.next), (2, &None));
    assert_eq!(last.complete, SearchCount::AtLeast { pages: 2 });
    library.close().await
}

#[tokio::test]
async fn copies_of_one_page_do_not_hide_another() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    for _ in 0..6 {
        library
            .page(
                top,
                "Opening checklist",
                &["Lights, heating, coffee. Then the letter box, then the answering machine."],
            )
            .await?;
    }
    let other = library
        .page(top, "Guests", &["An opening checklist for the hall."])
        .await?;
    let answer = library
        .search(library.member(), &query("checklist opening"))
        .await?;
    assert_eq!(answer.items.len(), 7);
    assert_eq!(answer.items[1].id, other);
    library.close().await
}
