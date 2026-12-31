//! A page that is read in one go or in parts, with all that is said about it.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, LiveOrTrashed, MarkdownBody, MarkdownVersion, Page, PageId, PathStep, TokenScope,
};
use zettel_test_support::fixtures::{TagWorld, Tree};

use super::support::{Stage, append, exchange, refused, replace};
use crate::mcp::Told;
use crate::support::Answer;

fn names(path: &[PathStep]) -> Vec<&str> {
    let names = path.iter().map(|step| match step {
        PathStep::Space { name } => name.as_str(),
        PathStep::Page { title } => title.as_str(),
        PathStep::Hidden => "?",
    });
    names.collect()
}

async fn part(stage: &Stage, page: PageId, part: u16) -> Result<MarkdownBody> {
    asked(stage, page, &format!("part={part}")).await?.json()
}

async fn asked(stage: &Stage, page: PageId, query: &str) -> Result<Answer> {
    let rest = format!("/markdown?{query}");
    let at = (page, rest.as_str());
    stage
        .ask(stage.member(), Method::GET, at, Value::Null)
        .await
}

/// The same for whoever has read the part before this one.
async fn next_part(
    stage: &Stage,
    page: PageId,
    part: u16,
    before: MarkdownVersion,
) -> Result<Answer> {
    let before = String::from(before);
    asked(stage, page, &format!("part={part}&expected={before}")).await
}

#[tokio::test]
async fn a_page_comes_with_what_the_next_step_needs() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    TagWorld::create(&stage.db, a, pages).await?;
    let read = stage.markdown(pages.child).await?;
    assert_eq!((read.id, read.title.as_str()), (pages.child, "Budget"));
    assert_eq!(names(&read.path), ["General", "Plan"]);
    let tags: Vec<_> = read.tags.iter().map(|tag| tag.as_str()).collect();
    assert_eq!(tags, ["internal", "Read me"]);
    let below: Vec<_> = read.subpages.pages.iter().map(|page| page.id).collect();
    assert_eq!(
        (read.subpages.count.get(), below),
        (1, vec![pages.restricted])
    );
    let address = format!("/p/{}", pages.child.0.simple());
    ensure!(
        read.url.starts_with("http://localhost:8080/w/"),
        "{}",
        read.url
    );
    ensure!(read.url.ends_with(&address), "{}", read.url);
    assert_eq!((read.part.get(), read.parts.get()), (1, 1));
    assert_eq!(read.state, LiveOrTrashed::Live);
    // Whatever answers with a page says the same.
    let page = stage.ask(stage.member(), Method::GET, (pages.child, ""), Value::Null);
    let page: Page = page.await?.json()?;
    assert_eq!((page.path, page.url), (read.path, read.url));
    // One in the trash says so, and where it was.
    let old = stage.markdown(pages.trashed).await?;
    assert_eq!(old.state, LiveOrTrashed::Trashed);
    assert_eq!(
        (names(&old.path), old.subpages.count.get()),
        (vec!["General"], 0)
    );

    // The guest has one page, and is not told what it is in.
    let at = (pages.extended, "/markdown");
    let read = stage.ask(&a.guest, Method::GET, at, Value::Null).await?;
    let read: MarkdownBody = read.json()?;
    assert_eq!(names(&read.path), ["?"]);
    stage.close().await
}

/// More than two parts of numbered lines, and the page that they are on.
async fn long(stage: &Stage) -> Result<PageId> {
    let tree = Tree::new(&stage.db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Long").await?;
    let line = |number: usize| format!("{number} {}", "wörd ".repeat(19).trim_end());
    let lines: Vec<_> = (0..1000).map(line).collect();
    let written = stage.write(page, append(&lines.join("\n\n"))).await?;
    written.json::<Value>()?;
    Ok(page)
}

#[tokio::test]
async fn the_parts_of_a_long_page_are_all_of_it() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let whole = stage.markdown(page).await?;
    assert_eq!((whole.part.get(), whole.parts.get()), (1, 1));
    let first = part(&stage, page, 1).await?;
    let parts = first.parts.get();
    ensure!(parts > 2, "{parts} parts");
    let mut text = String::new();
    let mut before = whole.version;
    for number in 1..=parts {
        // Also for whoever has read the whole text before.
        let read = next_part(&stage, page, number, before).await?;
        let read: MarkdownBody = read.json()?;
        before = read.version;
        assert_eq!((read.part.get(), read.parts.get()), (number, parts));
        assert_eq!(read.version, first.version);
        assert_eq!(read.version.body(), whole.version.body());
        let size = read.markdown.chars().count();
        ensure!(size <= MarkdownBody::PART_CHARS, "{size} characters");
        ensure!(read.markdown.ends_with("wörd\n") || read.markdown.ends_with("\n\n"));
        text += &read.markdown;
    }
    assert_eq!(text, whole.markdown);
    for wrong in [format!("{}", parts + 1), "0".to_owned(), "x".to_owned()] {
        let read = asked(&stage, page, &format!("part={wrong}")).await?;
        assert_eq!(read.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(read.error()?.field.as_deref(), Some("part"), "{wrong}");
    }
    // A short page is there as a whole, whoever asks.
    let whole = stage.settled(stage.pages.child).await?;
    assert_eq!(part(&stage, stage.pages.child, 1).await?, whole);
    stage.close().await
}

/// Every part was read, and no version says so. The text can still be replaced by whoever says that it may be whatever it
/// is, and is kept.
#[tokio::test]
async fn whoever_has_read_every_part_can_replace_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let first = part(&stage, page, 1).await?;
    let mut last = first.version;
    for number in 2..=first.parts.get() {
        let read: MarkdownBody = next_part(&stage, page, number, last).await?.json()?;
        last = read.version;
    }
    let refusal = stage.write(page, replace("Short\n", json!(last))).await?;
    refused(&refusal, ApiErrorCode::BodyChanged, "leave `expected` out")?;
    let before = stage.blocks(page).await?;
    let written = stage.write(page, replace("Short\n", Value::Null)).await?;
    written.json::<Value>()?;
    assert_eq!(stage.markdown(page).await?.markdown, "Short\n");
    let kept = stage.kept(page, before.version).await?;
    assert_eq!(kept, Some(before.blocks));
    stage.close().await
}

/// What stands at the cut would be missing or there twice, and nobody would know.
#[tokio::test]
async fn whoever_goes_on_reading_hears_that_the_page_has_changed() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let first = part(&stage, page, 1).await?;
    stage
        .write(page, append("One more"))
        .await?
        .json::<Value>()?;
    let next = next_part(&stage, page, 2, first.version).await?;
    refused(&next, ApiErrorCode::BodyChanged, "begin again with part 1")?;
    // Whoever does not ask goes on, and so does whoever begins again.
    stage.settled(page).await?;
    let now = part(&stage, page, 2).await?;
    assert_ne!(now.version, first.version);
    let next = next_part(&stage, page, 2, now.version).await?;
    assert_eq!(next.json::<MarkdownBody>()?, now);
    // It is short now, so that part is not there: that it has changed is what matters.
    let all = stage.write(page, replace("Short\n", Value::Null)).await?;
    all.json::<Value>()?;
    let gone = next_part(&stage, page, 2, now.version).await?;
    refused(&gone, ApiErrorCode::BodyChanged, "begin again with part 1")?;
    // Nor does the version of another page do.
    let other = stage.markdown(stage.pages.child).await?;
    let other = next_part(&stage, page, 1, other.version).await?;
    refused(&other, ApiErrorCode::BodyChanged, "begin again with part 1")?;
    stage.close().await
}

/// It would throw away what the writer has never seen.
#[tokio::test]
async fn whoever_has_read_a_part_changes_pieces_and_replaces_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let read = part(&stage, page, 2).await?;
    let before = stage.settled(page).await?;
    let all = stage.write(page, replace(&read.markdown, json!(read.version)));
    refused(
        &all.await?,
        ApiErrorCode::BodyChanged,
        "does not stand for all of the text",
    )?;
    assert_eq!(stage.markdown(page).await?, before);

    let line = read.markdown.lines().next().context("it is empty")?;
    let written = stage.write(page, exchange(line, "Another line", &read));
    let written: Value = written.await?.json()?;
    // Nor with what that answers.
    let all = stage.write(page, replace("x", written["version"].clone()));
    refused(
        &all.await?,
        ApiErrorCode::BodyChanged,
        "does not stand for all of the text",
    )?;
    // The parts from before and those from now do not belong together.
    let now = part(&stage, page, 1).await?;
    assert_ne!(now.version, read.version);
    stage.close().await
}

/// What a page is called that the text names can move every cut after it.
#[tokio::test]
async fn another_name_in_the_text_is_another_version_of_its_parts() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, named) = (long(&stage).await?, stage.pages.child);
    let link = format!("See [Budget](zettel:page/{})", named.0);
    stage.write(page, append(&link)).await?.json::<Value>()?;
    let before = part(&stage, page, 1).await?;
    let rename = json!({ "title": "Money" });
    let renamed = stage.ask(stage.member(), Method::PATCH, (named, ""), rename);
    renamed.await?.json::<Value>()?;
    let after = part(&stage, page, 1).await?;
    assert_eq!(after.version.body(), before.version.body());
    assert_ne!(after.version, before.version);
    let next = next_part(&stage, page, 2, before.version).await?;
    refused(&next, ApiErrorCode::BodyChanged, "begin again with part 1")?;
    stage.close().await
}

/// A model gets a part without asking for it, and all of a page that is short.
#[tokio::test]
async fn an_ai_client_gets_the_first_part_by_itself() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let a = &stage.world.a;
    let token = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let assistant = crate::mcp::Assistant::new(&stage.app, token);
    let read = assistant.call("read_page", json!({ "page_id": page }));
    let read = read.await?.done()?;
    let first = part(&stage, page, 1).await?;
    assert_eq!(read["markdown"], json!(first.markdown));
    assert_eq!(
        (&read["part"], &read["parts"]),
        (&json!(1), &json!(first.parts))
    );
    assert_eq!(read["path"], json!(["General"]));
    let last = json!({ "page_id": page, "part": first.parts });
    let last = assistant.call("read_page", last).await?.done()?;
    assert_eq!(last["version"], json!(first.version));
    stage.close().await
}

/// The way that `read_page` tells a model to go: every part, and then the page as a whole without a version.
#[tokio::test]
async fn an_ai_client_reads_every_part_and_replaces_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = long(&stage).await?;
    let before = stage.markdown(page).await?.markdown;
    let a = &stage.world.a;
    let token = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let assistant = crate::mcp::Assistant::new(&stage.app, token);
    let read = assistant.call("read_page", json!({ "page_id": page }));
    let mut read = read.await?.done()?;
    let mut text = read["markdown"].as_str().context("no text")?.to_owned();
    let parts = read["parts"].as_u64().context("no number")?;
    ensure!(parts > 2, "{parts} parts");
    for part in 2..=parts {
        let next = json!({ "page_id": page, "part": part, "expected": read["version"] });
        read = assistant.call("read_page", next).await?.done()?;
        text += read["markdown"].as_str().context("no text")?;
    }
    assert_eq!(text, before);

    // The version of a part stands for that part, and the refusal says how it goes.
    let mut all = json!({ "page_id": page, "mode": "replace", "markdown": "Short\n" });
    all["expected"] = read["version"].clone();
    let told = assistant.call("write_page", all.clone()).await?;
    let says_how =
        matches!(&told, Told::Refused(error) if error.to_string().contains("leave `expected` out"));
    ensure!(says_how, "{told:?}");
    assert_eq!(stage.markdown(page).await?.markdown, before);
    all.as_object_mut()
        .context("no arguments")?
        .remove("expected");
    let written = assistant.call("write_page", all).await?.done()?;
    assert_eq!(stage.markdown(page).await?.markdown, "Short\n");
    // And there is a way back to what was there.
    let kept = json!({ "page_id": page, "version_id": written["undo_version_id"] });
    assistant.call("restore_version", kept).await?.done()?;
    assert_eq!(stage.markdown(page).await?.markdown, before);
    stage.close().await
}
