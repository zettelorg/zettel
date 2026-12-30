//! What a program writes, as blocks: what is stored, what is refused, and that it is one or the other.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, BodyPoint, ChangeKey, IndexState, PageVersion, SearchResponse, TokenScope,
    WIRE_LIMITS,
};
use zettel_test_support::fixtures::{Tree, paragraph};
use zettel_test_support::until;

use super::support::{Stage, append, exchange, refused, replace, version_of};
use crate::tenancy::{send, send_with_token, uri};

fn lines(texts: &[&str]) -> Value {
    json!(texts.iter().map(|text| paragraph(text)).collect::<Vec<_>>())
}

#[tokio::test]
async fn what_is_added_is_one_entry_and_there_when_the_answer_comes() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let entries = stage.entries(page).await?;
    let body = json!({ "mode": "append", "blocks": lines(&["three", "four", "five"]) });
    let written = stage.write_blocks(page, body).await?;
    let written: PageVersion = serde_json::from_value(version_of(&written)?)?;
    let read = stage.blocks(page).await?;
    assert_eq!(read.version.on(page).unread(), written.on(page));
    let expected = ["The first line", "The second line", "three", "four", "five"];
    assert_eq!(stage.lines(page).await?, expected);
    assert_eq!(stage.entries(page).await?, entries + 1);
    // By whom, the log says.
    let author =
        "SELECT author_id::text FROM page_doc_update WHERE page_id = $1::uuid ORDER BY seq DESC";
    let authors = stage.db.texts(author, &[&page.0.to_string()]).await?;
    assert_eq!(authors[0], Some(stage.member().id.0.to_string()));
    stage.close().await
}

/// The text goes a longer way into search than a title: it is saved, stored for search, and read into the index.
#[tokio::test]
async fn whoever_writes_a_page_and_searches_at_once_finds_it_or_hears_that_it_is_missing()
-> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    for word in ["marigold", "zinnia", "lighthouse"] {
        stage.write(page, append(word)).await?.json::<Value>()?;
        let search = json!({ "text": word, "filters": [], "sort": "best" });
        until("the word is found", async || {
            let at = uri(&stage.world.a, "/search");
            let answer = send(
                &stage.app,
                stage.member(),
                Method::POST,
                &at,
                search.clone(),
            );
            let answer: SearchResponse = answer.await?.json()?;
            let is_there = answer.hits.iter().any(|hit| hit.page.id == page);
            assert!(
                is_there || answer.index == IndexState::Building,
                "{answer:?}"
            );
            Ok(is_there)
        })
        .await?;
    }
    stage.close().await
}

/// What a person types is not in the index before they pause. A program of theirs that looks for something else gets an
/// answer that is complete, and is told so.
#[tokio::test]
async fn a_program_is_not_told_that_the_text_of_its_person_is_missing() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, member) = (&stage.world.a, stage.member());
    let secret = a.api_token(&stage.db, member, TokenScope::Read).await?;
    let state = async || {
        let search = json!({ "text": "marigold", "filters": [], "sort": "best" });
        let at = uri(a, "/search");
        let answer = send_with_token(&stage.app, &secret, Method::POST, &at, search);
        anyhow::Ok(answer.await?.json::<SearchResponse>()?.index)
    };
    until("the index has every page", async || {
        Ok(state().await? == IndexState::Ready)
    })
    .await?;
    let mut mia = stage.open(stage.pages.child, member, 7001).await?;
    for number in 0..3 {
        mia.write(&format!("Line {number}.")).await?;
        mia.saved().await?;
        assert_eq!(state().await?, IndexState::Ready);
    }
    stage.close().await
}

/// A copy of a block from the page, with the id that it has there.
#[tokio::test]
async fn a_block_that_is_added_twice_gets_an_id_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let first = stage.blocks(page).await?.blocks[0].clone();
    let body = json!({ "mode": "append", "blocks": [first, first] });
    stage.write_blocks(page, body).await?.json::<Value>()?;
    let blocks = stage.blocks(page).await?.blocks;
    let ids: std::collections::BTreeSet<_> = blocks.iter().map(|it| it.id.clone()).collect();
    assert_eq!((blocks.len(), ids.len()), (4, 4));
    assert_eq!(blocks[0], first);
    stage.close().await
}

/// Somebody may have written something just before, which whoever adds a line has not read. So the answer to
/// that is no leave to replace it.
#[tokio::test]
async fn whoever_only_adds_something_has_not_read_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let mut ana = stage.open(page, stage.member(), 7001).await?;
    ana.write("What nobody has read yet").await?;
    ana.saved().await?;
    let added = stage.write(page, append("Mine")).await?;
    let version = version_of(&added)?;
    let all = stage
        .write(page, replace("Mine alone", version.clone()))
        .await?;
    refused(
        &all,
        ApiErrorCode::BodyChanged,
        "does not stand for all of the text",
    )?;
    let body = json!({ "mode": "append", "blocks": lines(&["Mine as well"]) });
    let added = stage.write_blocks(page, body).await?;
    let all = json!({ "mode": "replace", "blocks": [], "expected": version_of(&added)? });
    let all = stage.write_blocks(page, all).await?;
    refused(&all, ApiErrorCode::BodyChanged, "read it again")?;
    // A piece says what it is about, so nothing goes that they do not know.
    let added = stage.write(page, append("The last")).await?;
    let piece = json!({ "mode": "exchange", "expected": version_of(&added)?,
                        "pieces": [{ "old": "The last", "new": "The end" }] });
    stage.write(page, piece).await?.json::<Value>()?;
    let expected = [
        "What nobody has read yet",
        "The first line",
        "The second line",
        "Mine",
        "Mine as well",
        "The end",
    ];
    assert_eq!(stage.lines(page).await?, expected);
    stage.close().await
}

#[tokio::test]
async fn only_the_version_that_was_read_is_replaced() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let read = stage.blocks(page).await?;
    let markdown = stage.markdown(page).await?;
    let all = |expected: Value| json!({ "mode": "replace", "blocks": lines(&["new"]), "expected": expected });
    let (generation, seq, writer) = read.version.on(page).parts();
    for other in [
        BodyPoint::new(generation, seq - 1, writer),
        BodyPoint::new(generation, seq + 1, writer),
        BodyPoint::new(generation + 1, seq, writer),
        // The same number after a backup was restored.
        BodyPoint::new(generation, seq, Uuid::now_v7()),
    ] {
        let refusal = stage
            .write_blocks(page, all(json!(PageVersion::of(page, other))))
            .await?;
        refused(&refusal, ApiErrorCode::BodyChanged, "read it again")?;
    }
    assert_eq!(stage.blocks(page).await?, read);

    let written = stage.write_blocks(page, all(json!(read.version))).await?;
    let now = version_of(&written)?;
    assert_eq!(json!(stage.blocks(page).await?.version), now);
    assert_eq!(stage.lines(page).await?, ["new"]);
    let kept = stage.kept(page, read.version).await?;
    assert_eq!(kept, Some(read.blocks));
    // Older by one edit, in both forms.
    let refusal = stage.write_blocks(page, all(json!(read.version))).await?;
    refused(&refusal, ApiErrorCode::BodyChanged, "read it again")?;
    let refusal = stage
        .write(page, exchange("first", "last", &markdown))
        .await?;
    refused(&refusal, ApiErrorCode::BodyChanged, "read it again")?;

    // Whoever has replaced all of it knows what is there, and says so with what came back.
    let written = stage.write_blocks(page, all(now)).await?;
    assert_eq!(
        json!(stage.blocks(page).await?.version),
        version_of(&written)?
    );
    let whatever = stage.write_blocks(page, all(Value::Null)).await?;
    whatever.json::<Value>()?;
    stage.close().await
}

/// The first change could be made, and the second cannot.
#[tokio::test]
async fn a_change_that_is_refused_has_not_happened_and_nobody_saw_any_of_it() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let mut ana = stage.open(page, stage.member(), 7001).await?;
    let read = stage.blocks(page).await?;
    let comment = json!({ "type": "comment", "thread_id": zettel_api::ThreadId::generate() });
    let commented = json!({ "type": "text", "text": "x", "marks": [comment] });
    for unwritable in [
        json!({ "type": "unsupported", "name": "chart", "text": "" }),
        json!({ "type": "paragraph", "text": [commented] }),
    ] {
        let mut blocks = json!(read.blocks);
        blocks[0]["content"]["text"][0]["text"] = "changed".into();
        let last = json!({ "id": null, "indent": 0, "content": unwritable });
        let blocks = blocks.as_array_mut().map(std::mem::take);
        let blocks: Vec<_> = blocks.into_iter().flatten().chain([last]).collect();
        for body in [
            json!({ "mode": "replace", "blocks": blocks, "expected": read.version }),
            json!({ "mode": "replace", "blocks": blocks, "expected": null }),
            json!({ "mode": "append", "blocks": blocks }),
        ] {
            let answer = stage.write_blocks(page, body).await?;
            refused(&answer, ApiErrorCode::BadRequest, "block 2")?;
            assert_eq!(answer.error()?.field.as_deref(), Some("blocks"));
        }
    }
    assert_eq!(stage.blocks(page).await?, read);
    ana.write("Undisturbed").await?;
    ana.saved().await?;
    let expected = ["Undisturbed", "The first line", "The second line"];
    assert_eq!(ana.browser.lines()?, expected);
    // Her own line comes back to nobody.
    assert_eq!(ana.browser.entries, 0);
    stage.close().await
}

#[tokio::test]
async fn what_is_too_much_for_a_request_or_a_page_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let limit = WIRE_LIMITS.body_request_bytes;
    let empty = append("").to_string().len();
    let fits = "a".repeat(limit - empty);
    for (text, is_fine) in [(format!("{fits}a"), false), (fits, true)] {
        let answer = stage.write(page, append(&text)).await?;
        if is_fine {
            answer.json::<Value>()?;
        } else {
            refused(&answer, ApiErrorCode::PayloadTooLarge, "request")?;
        }
    }
    let read = stage.blocks(page).await?;
    // Twice eight are too many for the document.
    let text = "b".repeat(limit - empty);
    let answer = stage.write(page, append(&text)).await?;
    refused(&answer, ApiErrorCode::PayloadTooLarge, "page")?;
    assert_eq!(stage.blocks(page).await?, read);
    // The room has read the page again, and goes on.
    stage
        .write(page, append("A short one"))
        .await?
        .json::<Value>()?;
    stage.close().await
}

/// A short block takes some fifty times as much memory as is stored of it, so few bytes were enough to end a
/// server.
#[tokio::test]
async fn a_page_has_a_limit_of_blocks_and_of_what_is_in_them() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let read = stage.blocks(page).await?;
    let max = WIRE_LIMITS.page_blocks;
    let empty = json!({ "indent": 0, "content": { "type": "paragraph", "text": [] } });
    let bold = |it: usize| match it % 2 {
        0 => json!({ "type": "text", "text": "a", "marks": [] }),
        _ => json!({ "type": "text", "text": "a", "marks": [{ "type": "bold" }] }),
    };
    let letters = |count| {
        let text: Vec<_> = (0..count).map(bold).collect();
        json!({ "indent": 0, "content": { "type": "paragraph", "text": text } })
    };
    let version = json!(read.version);
    for (what, mut blocks, words) in [
        ("blocks", vec![empty.clone(); max], "20,000 blocks"),
        // More than a page may weigh here, and than what is read at all.
        ("letters", vec![letters(50_000)], "page would"),
        ("more letters", vec![letters(150_000)], "smaller parts"),
    ] {
        let body = json!({ "mode": "append", "blocks": blocks });
        let answer = stage.write_blocks(page, body).await?;
        refused(&answer, ApiErrorCode::PayloadTooLarge, words).context(what)?;
        blocks.push(empty.clone());
        let body = json!({ "mode": "replace", "blocks": blocks, "expected": version });
        let answer = stage.write_blocks(page, body).await?;
        refused(&answer, ApiErrorCode::PayloadTooLarge, "").context(what)?;
    }
    // The last one would be a short line of text, and only the parser needs more for it than there is.
    for (markdown, words) in [
        ("a\n\n".repeat(max + 1), ""),
        ("[".repeat(400_000), "smaller parts"),
    ] {
        for body in [append(&markdown), replace(&markdown, Value::Null)] {
            let answer = stage.write(page, body).await?;
            refused(&answer, ApiErrorCode::PayloadTooLarge, words)?;
        }
    }
    assert_eq!(stage.blocks(page).await?, read);
    let rest = "a\n\n".repeat(max - 2);
    stage.write(page, append(&rest)).await?.json::<Value>()?;
    assert_eq!(stage.lines(page).await?.len(), max);
    stage.close().await
}

/// Two notes that a script has made with one request each have been written equally often, by the same server.
#[tokio::test]
async fn a_version_that_was_read_does_for_no_other_page() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let top = stage.pages.team.top();
    let (shopping, contract) = (
        tree.page(top, "Shopping").await?,
        tree.page(top, "Contract").await?,
    );
    stage
        .write(shopping, append("milk"))
        .await?
        .json::<Value>()?;
    stage
        .write(contract, append("Clause 1"))
        .await?
        .json::<Value>()?;
    let (blocks, markdown) = (
        stage.blocks(shopping).await?,
        stage.markdown(shopping).await?,
    );
    let own = stage.blocks(contract).await?.version;
    assert_eq!(
        own.on(contract),
        blocks.version.on(shopping),
        "this proves nothing"
    );

    let all = json!({ "mode": "replace", "blocks": blocks.blocks, "expected": blocks.version });
    let answer = stage.write_blocks(contract, all).await?;
    refused(&answer, ApiErrorCode::BodyChanged, "read it again")?;
    let all = replace(&markdown.markdown, json!(markdown.version));
    let answer = stage.write(contract, all).await?;
    refused(&answer, ApiErrorCode::BodyChanged, "read it again")?;
    let piece = exchange("Clause 1", "", &markdown);
    let answer = stage.write(contract, piece).await?;
    refused(&answer, ApiErrorCode::BodyChanged, "read it again")?;
    assert_eq!(stage.lines(contract).await?, ["Clause 1"]);
    stage.close().await
}

/// It is asked for the page of another workspace, by people and by programs, with everything else in order.
#[tokio::test]
async fn nothing_is_written_on_a_server_that_keeps_no_rooms() -> Result<()> {
    let stage = Stage::new().await?;
    let app = crate::support::App::new(&stage.db);
    let uri = stage.uri(stage.pages.child, "/markdown");
    let call = app.call(Method::PUT, &uri).cookie(stage.member());
    let answer = call.json(append("x").to_string()).send().await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));
    stage.close().await
}

/// Eight megabytes of blocks are some hundred in memory. Nobody makes the server do that for a page that they cannot
/// write on, so whoever cannot hears that, and nothing of what is wrong with the text.
#[tokio::test]
async fn a_text_is_not_read_before_the_page_and_the_right_to_write_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let nowhere = zettel_api::PageId(Uuid::now_v7());
    let no_json = "x".repeat(3 << 20);
    for (who, page, expected) in [
        (&a.guest, nowhere, (404, ApiErrorCode::NotFound)),
        (&a.guest, pages.child, (404, ApiErrorCode::NotFound)),
        (&a.guest, pages.extended, (403, ApiErrorCode::Forbidden)),
        (&a.owner, pages.trashed, (409, ApiErrorCode::PageTrashed)),
        (&a.member, pages.child, (400, ApiErrorCode::BadRequest)),
    ] {
        for rest in ["/body", "/markdown"] {
            for key in [None, Some(ChangeKey::generate())] {
                let call = stage.app.call(Method::PUT, &stage.uri(page, rest));
                let call = call.cookie(who).json(no_json.clone());
                let call = match key {
                    Some(key) => call.key(key),
                    None => call,
                };
                let told = call.send().await?.refused_as()?;
                assert_eq!(told, expected, "{} {rest} {key:?}", who.email);
            }
        }
    }
    stage.close().await
}
