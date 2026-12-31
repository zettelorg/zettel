//! Markdown, read and written back: what stays, what is said to be lost, and what the names in it are.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, Block, BlockColor, BlockContent, Inline, Mark, MarkdownBody, PageId, ThreadId,
    TokenScope,
};
use zettel_doc::blocks::comment_mark;
use zettel_doc::engine::{Attributes, Element, MarkName, Node, TextRun};
use zettel_test_support::fixtures::{Bodies, Tree};
use zettel_test_support::until_equal;

use super::support::{Stage, append, exchange, refused, replace, version_of};

fn line(runs: Vec<TextRun>, id: &str) -> Node {
    let element = Element::new("textBlock").with_attribute("id", id);
    element.with_child(Node::Text(runs)).into()
}

/// A page with colours and a comment, as people make it in the editor.
async fn drawn(stage: &Stage) -> Result<PageId> {
    let tree = Tree::new(&stage.db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Soup").await?;
    let red = Attributes::from([
        ("text".to_owned(), "rose".into()),
        ("background".to_owned(), zettel_doc::engine::AttrValue::Null),
    ]);
    let comment = comment_mark(ThreadId::generate());
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    let nodes = vec![
        line(
            vec![
                TextRun::new("Red ").with_mark(MarkName::plain("color"), red),
                TextRun::new("beets and "),
                TextRun::new("onions").with_mark(comment.name, comment.attributes),
                TextRun::new(" for fuor people"),
            ],
            "a",
        ),
        line(vec![TextRun::new("Peel them")], "b"),
        line(vec![TextRun::new("Cook them")], "c"),
    ];
    bodies.draw(page, nodes).await?;
    Ok(page)
}

fn marks(block: &Block) -> Vec<Mark> {
    let line = block.content.as_line().map(|(_, line)| line);
    let inlines = line.unwrap_or_default().iter();
    inlines
        .flat_map(|inline| match inline {
            Inline::Text { marks, .. } => marks.clone(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => Vec::new(),
        })
        .collect()
}

#[tokio::test]
async fn one_word_is_corrected_and_everything_else_stays() -> Result<()> {
    let stage = Stage::new().await?;
    let page = drawn(&stage).await?;
    let before = stage.blocks(page).await?;
    let mut ana = stage.open(page, stage.member(), 7001).await?;
    let read = stage.markdown(page).await?;
    ensure!(read.loses.len() == 2, "{:?}", read.loses);

    // She types two blocks further down, and it is on its way.
    ana.browser.type_into(2, " slowly.")?;
    let corrected = stage.write(page, exchange("fuor", "four", &read)).await?;
    ana.send_all().await?;
    ana.saved().await?;
    let written: Value = corrected.json()?;
    assert_eq!(written["lost"], json!([]));

    let after = stage.blocks(page).await?;
    let expected = [
        "Red beets and onions for four people",
        "Peel them",
        " slowly.Cook them",
    ];
    assert_eq!(stage.lines(page).await?, expected);
    assert_eq!(marks(&after.blocks[0]), marks(&before.blocks[0]));
    ensure!(marks(&after.blocks[0]).len() == 2, "the comment is gone");
    let ids = |blocks: &[Block]| blocks.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&after.blocks), ids(&before.blocks));
    // The change is one edit, of the four letters and nothing beside them.
    let sizes = "SELECT octet_length(data)::text FROM page_doc_update WHERE page_id = $1::uuid ORDER BY seq";
    let sizes = stage.db.texts(sizes, &[&page.0.to_string()]).await?;
    assert_eq!(sizes.len(), 2);
    let size: usize = sizes[0].as_deref().context("no size")?.parse()?;
    ensure!(size < 60, "the edit has {size} bytes");
    let kept = stage.kept(page, before.version).await?;
    assert_eq!(kept, Some(before.blocks));
    stage.close().await
}

#[tokio::test]
async fn writing_back_what_was_read_stores_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let soup = drawn(&stage).await?;
    for page in [
        soup,
        stage.pages.extended,
        stage.pages.child,
        stage.pages.diary,
    ] {
        let read = stage.settled(page).await?;
        let entries = stage.entries(page).await?;
        let written = stage.write(page, replace(&read.markdown, json!(read.version)));
        assert_eq!(version_of(&written.await?)?, json!(read.version));
        assert_eq!(stage.markdown(page).await?, read);
        assert_eq!(stage.entries(page).await?, entries);
    }
    stage.close().await
}

#[tokio::test]
async fn a_piece_has_to_be_there_exactly_once() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let read = stage.settled(page).await?;
    for (old, words) in [
        ("line", "occurs 2 times"),
        ("third", "is nowhere in the page"),
    ] {
        let answer = stage.write(page, exchange(old, "x", &read)).await?;
        refused(&answer, ApiErrorCode::BadRequest, words)?;
        assert_eq!(answer.error()?.field.as_deref(), Some("pieces"));
    }
    let piece = json!({ "old": "first", "new": "1st" });
    let twice = json!({ "mode": "exchange", "pieces": [piece, piece], "expected": read.version });
    refused(
        &stage.write(page, twice).await?,
        ApiErrorCode::BadRequest,
        "overlap",
    )?;
    let many = json!({ "mode": "exchange", "pieces": vec![piece; 51], "expected": read.version });
    refused(
        &stage.write(page, many).await?,
        ApiErrorCode::BadRequest,
        "at most 50 pieces at once",
    )?;
    assert_eq!(stage.markdown(page).await?, read);
    stage.close().await
}

/// `Salaries` is the member's alone, and the owner reads the page that links to it.
#[tokio::test]
async fn titles_are_those_that_the_reader_may_see() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, secret) = (stage.pages.root, stage.pages.restricted);
    let guest = stage.world.a.guest.id;
    let markdown = format!(
        "See [Salaries](zettel:page/{0}) and [my words](zettel:page/{0}), says [@Gus](zettel:user/{1})",
        secret.0, guest.0
    );
    stage
        .write(page, append(&markdown))
        .await?
        .json::<Value>()?;
    let blocks = stage.blocks(page).await?.blocks;
    let last = blocks.last().context("nothing was added")?;
    let BlockContent::Paragraph { text } = &last.content else {
        anyhow::bail!("{last:?}");
    };
    ensure!(
        text.contains(&Inline::PageLink { page_id: secret }),
        "{text:?}"
    );

    let read_by = async |who| -> Result<MarkdownBody> {
        let read = stage.ask(who, Method::GET, (page, "/markdown"), Value::Null);
        read.await?.json()
    };
    let by_member = read_by(stage.member()).await?;
    ensure!(by_member.markdown.contains("[Salaries]"), "{by_member:?}");
    ensure!(by_member.markdown.contains("[@"), "{by_member:?}");
    let by_owner = read_by(&stage.world.a.owner).await?;
    ensure!(
        by_owner.markdown.contains("[Page](zettel:page/"),
        "{by_owner:?}"
    );
    ensure!(by_owner.markdown.contains("[my words"), "{by_owner:?}");
    ensure!(!by_owner.markdown.contains("Salaries"), "{by_owner:?}");
    // The same page, and another text.
    assert_eq!(by_owner.version.body(), by_member.version.body());
    assert_ne!(by_owner.version, by_member.version);

    // The owner writes back what they read, with a word more, and the link stays what it was.
    let more = format!("{}\nMore\n", by_owner.markdown);
    let written = stage.ask(
        &stage.world.a.owner,
        Method::PUT,
        (page, "/markdown"),
        replace(&more, json!(by_owner.version)),
    );
    written.await?.json::<Value>()?;
    let after = stage.markdown(page).await?;
    ensure!(after.markdown.contains("[Salaries]"), "{after:?}");
    stage.close().await
}

#[tokio::test]
async fn a_title_that_has_changed_does_not_become_somebodys_words() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, named) = (stage.pages.root, stage.pages.child);
    let link = format!("Ask in [Budget](zettel:page/{})", named.0);
    stage.write(page, append(&link)).await?.json::<Value>()?;
    let read = stage.markdown(page).await?;
    let rename = json!({ "title": "Money", "expected_titles": ["Budget"] });
    let renamed = stage.ask(stage.member(), Method::PATCH, (named, ""), rename);
    renamed.await?.json::<Value>()?;

    let all = replace(&read.markdown, json!(read.version));
    let answer = stage.write(page, all).await?;
    refused(&answer, ApiErrorCode::BodyChanged, "read it again")?;
    // A piece beside the name can be changed. Whoever did that has not read the new name all the same.
    let written = stage
        .write(page, exchange("Ask in", "Look at", &read))
        .await?;
    let version = version_of(&written)?;
    let answer = stage.write(page, replace("All of it", version)).await?;
    refused(
        &answer,
        ApiErrorCode::BodyChanged,
        "does not stand for all of the text",
    )?;
    // The old name is not there to be found.
    let again = stage.markdown(page).await?;
    let answer = stage.write(page, exchange("Budget", "x", &again)).await?;
    refused(&answer, ApiErrorCode::BadRequest, "is nowhere in the page")?;
    ensure!(again.markdown.contains("Look at [Money]"), "{again:?}");
    let written = stage
        .write(page, exchange("Look at", "See", &again))
        .await?;
    let version = version_of(&written)?;
    assert_eq!(json!(stage.markdown(page).await?.version), version);
    stage.close().await
}

#[tokio::test]
async fn what_markdown_cannot_say_is_said_when_it_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let page = drawn(&stage).await?;
    let before = stage.blocks(page).await?.version;
    let written = stage
        .write(page, replace("Something else\n", Value::Null))
        .await?;
    let written: Value = written.json()?;
    let lost = written["lost"].as_array().context("no list")?;
    ensure!(lost.contains(&json!("color")), "{lost:?}");
    // It can be had back from the version before.
    let kept = stage.kept(page, before).await?.context("nothing is kept")?;
    let color = Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    };
    ensure!(marks(&kept[0]).contains(&color), "{kept:?}");
    stage.close().await
}

#[tokio::test]
async fn a_program_reads_and_writes_as_far_as_its_token_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.child);
    let reads = a.api_token(&stage.db, &a.member, TokenScope::Read).await?;
    let writes = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let at = (page, "/markdown");
    let theirs = stage.settled(page).await?;
    for secret in [&reads, &writes] {
        let read = stage.ask_with(secret, Method::GET, at, Value::Null).await?;
        assert_eq!(read.json::<MarkdownBody>()?, theirs);
    }
    let refusal = stage.ask_with(&reads, Method::PUT, at, append("x")).await?;
    refused(&refusal, ApiErrorCode::Forbidden, "token")?;
    let written = stage
        .ask_with(&writes, Method::PUT, at, append("x"))
        .await?;
    written.json::<Value>()?;
    // What became of it is in the list of whoever made the token.
    // So is that the other one was refused.
    let outcomes = "SELECT outcome FROM token_activity WHERE operation = 'write_page'
                     AND subject_id = $1::uuid ORDER BY outcome";
    let written = ["done", "forbidden"].map(|outcome| Some(outcome.to_owned()));
    let id = page.0.to_string();
    until_equal("it is written down", &written.to_vec(), async || {
        stage.db.texts(outcomes, &[&id]).await
    })
    .await?;
    stage.close().await
}
