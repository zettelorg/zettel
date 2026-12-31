//! One section of a page, for whoever wants no more of it.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, MarkdownBody, PageId, TokenScope};

use super::support::{Stage, append, exchange, refused, replace};
use crate::mcp::Told;
use crate::support::Answer;

async fn under(stage: &Stage, page: PageId, query: &str) -> Result<Answer> {
    let rest = format!("/markdown?{query}");
    let at = (page, rest.as_str());
    stage
        .ask(stage.member(), Method::GET, at, Value::Null)
        .await
}

#[tokio::test]
async fn a_heading_comes_with_what_stands_under_it_and_nothing_else() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let text = "Intro\n\n# House\n\nOld\n\n## 1955\n\nA new roof.\n\n# Garden\n\n## 1955\n\nPears";
    let written = stage.write(page, replace(text, Value::Null)).await?;
    written.json::<Value>()?;
    let whole = stage.markdown(page).await?;
    let read: MarkdownBody = under(&stage, page, "heading=House").await?.json()?;
    assert_eq!(read.markdown, "# House\n\nOld\n\n## 1955\n\nA new roof.\n");
    assert_eq!((read.part.get(), read.parts.get()), (1, 1));
    assert_eq!(read.headings, Vec::<String>::new());
    assert_eq!((&read.title, &read.path), (&whole.title, &whole.path));
    let version = String::from(whole.version);
    let own = String::from(read.version);
    let with_part = format!("heading=%23%20House&part=1&expected={own}");
    let mut again: MarkdownBody = under(&stage, page, &with_part).await?.json()?;
    // When the page was edited is known a moment after the answer to whoever has written there.
    again.edited_at = read.edited_at;
    assert_eq!(again, read);
    // It is told from that of the page, so neither goes on from the other.
    assert_ne!(own, version);
    for (query, field, words) in [
        (
            format!("part=1&expected={own}"),
            "heading",
            "send the same `heading`",
        ),
        (
            format!("heading=House&expected={version}"),
            "expected",
            "this version is of the page",
        ),
    ] {
        let answer = under(&stage, page, &query).await?;
        refused(&answer, ApiErrorCode::BadRequest, words)?;
        assert_eq!(answer.error()?.field.as_deref(), Some(field), "{query}");
    }

    // It is a piece of the page and no more: that much can be changed with it.
    let all = stage.write(page, replace("x", json!(read.version))).await?;
    refused(
        &all,
        ApiErrorCode::BodyChanged,
        "does not stand for all of the text",
    )?;
    let written = stage.write(page, exchange("A new roof.", "A new door.", &read));
    written.await?.json::<Value>()?;
    let now = stage.markdown(page).await?.markdown;
    assert_eq!(now, whole.markdown.replace("roof", "door"));

    // One that is not there, or twice, is answered with those that are.
    for (query, words) in [
        ("heading=Cellar", "no heading of the page says this"),
        ("heading=1955", "2 headings of the page say this"),
        ("heading=1955", "leave out `heading`"),
    ] {
        let answer = under(&stage, page, query).await?;
        refused(&answer, ApiErrorCode::BadRequest, words)?;
        let error = answer.error()?;
        assert_eq!(error.field.as_deref(), Some("heading"));
        ensure!(error.message.contains("# Garden\n## 1955"), "{error:?}");
    }
    let empty = under(&stage, page, "heading=%20").await?;
    refused(&empty, ApiErrorCode::BadRequest, "heading")?;
    stage.close().await
}

/// Three years of so many lines that no two of them are in one part.
async fn chronicle(stage: &Stage) -> Result<PageId> {
    let page = stage.pages.child;
    let year = |year: u16| {
        let lines = (0..300).map(|line| format!("{year}, {line}: {}", "wörd ".repeat(18)));
        format!("## {year}\n\n{}", lines.collect::<Vec<_>>().join("\n\n"))
    };
    let years = [1953, 1954, 1955].map(year).join("\n\n");
    let text = format!("# House history\n\n{years}\n\n# Sources\n\nLetters");
    stage.write(page, append(&text)).await?.json::<Value>()?;
    Ok(page)
}

/// A model that is asked about one year reads the beginning and that year, and not all the parts between them.
#[tokio::test]
async fn a_page_in_parts_says_its_headings_and_an_ai_client_reads_the_right_one() -> Result<()> {
    let stage = Stage::new().await?;
    let page = chronicle(&stage).await?;
    let a = &stage.world.a;
    let token = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let assistant = crate::mcp::Assistant::new(&stage.app, token);
    let read = async |mut asked: Value| {
        asked["page_id"] = json!(page);
        assistant.call("read_page", asked).await?.done()
    };
    let first = read(json!({})).await?;
    ensure!(first["parts"].as_u64() > Some(2), "{}", first["parts"]);
    let headings = [
        "# House history",
        "## 1953",
        "## 1954",
        "## 1955",
        "# Sources",
    ];
    assert_eq!(first["headings"], json!(headings));
    let year = read(json!({ "heading": headings[3] })).await?;
    let text = year["markdown"].as_str().context("no text")?;
    ensure!(text.starts_with("## 1955\n\n1955, 0: wörd"), "{text}");
    ensure!(text.contains("1955, 299:") && !text.contains("1954"));
    assert_eq!(year["parts"], json!(1));
    assert!(year.get("headings").is_none(), "it is all there");

    // What is too long by itself has parts of its own, and the headings in it.
    let mut all = read(json!({ "heading": "House history" })).await?;
    let parts = all["parts"].as_u64().context("no number")?;
    assert_eq!(all["headings"], json!(headings[..4]));
    // Its second part is not that of the page, and whoever forgets the heading hears it.
    let forgot = json!({ "page_id": page, "part": 2, "expected": all["version"] });
    let told = assistant.call("read_page", forgot).await?;
    let says_how = matches!(&told, Told::Refused(error) if error.to_string().contains("send the same `heading`"));
    ensure!(says_how, "{told:?}");
    let mut text = String::new();
    for part in 1..=parts {
        let next = json!({ "heading": "House history", "part": part, "expected": all["version"] });
        all = read(next).await?;
        // With the first part alone.
        assert_eq!(all.get("headings").is_some(), part == 1, "{part}");
        text += all["markdown"].as_str().context("no text")?;
    }
    let whole = stage.markdown(page).await?.markdown;
    ensure!(whole.contains(&text) && text.contains("1955, 299:"));
    ensure!(!text.contains("Sources"));
    stage.close().await
}
