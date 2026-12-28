//! The older versions of a page: who gets at them, what they say, and how one comes back.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, AuditAction, Block, BlockChange, BlockContent, BlockId, Inline, KeptVersion,
    MarkdownLoss, PageId, RestoredVersion, TokenScope, VersionBody, VersionCause, VersionChange,
    VersionChanges, VersionId, VersionList, VersionMarkdown,
};
use zettel_doc::engine::{Element, TextRun};
use zettel_test_support::fixtures::{Actor, Bodies, Tree, paragraph};

use super::support::{Stage, append, refused, replace, text_of};
use crate::tenancy::{send, uri};

impl Stage {
    async fn versions(&self, page: PageId) -> Result<Vec<KeptVersion>> {
        let list = self.ask(self.member(), Method::GET, (page, "/versions"), Value::Null);
        Ok(list.await?.json::<VersionList>()?.versions)
    }

    async fn version(
        &self,
        who: &Actor,
        page: PageId,
        version: VersionId,
        rest: &str,
    ) -> Result<Value> {
        let rest = format!("/versions/{}{rest}", version.0);
        let answer = self.ask(who, Method::GET, (page, &rest), Value::Null);
        answer.await?.json()
    }

    async fn restore(&self, page: PageId, version: VersionId) -> Result<RestoredVersion> {
        let rest = format!("/versions/{}/restore", version.0);
        let restored = self.ask(self.member(), Method::POST, (page, &rest), Value::Null);
        restored.await?.json()
    }

    async fn older(&self, page: PageId, blocks: &[Block]) -> Result<VersionId> {
        let bodies = Bodies::new(&self.db, &self.world.a).await?;
        bodies.older_version(page, blocks).await
    }
}

fn texts(blocks: &[Block]) -> Vec<String> {
    blocks.iter().map(|it| text_of(&it.content)).collect()
}

/// Every route about a version, or about all of them.
fn routes(version: VersionId) -> Vec<(Method, String, Value)> {
    let at = |rest: &str| format!("/versions/{}{rest}", version.0);
    vec![
        (Method::GET, at(""), Value::Null),
        (Method::GET, at("/markdown"), Value::Null),
        (Method::GET, at("/changes"), Value::Null),
        (Method::GET, at("/changes?with=now"), Value::Null),
        (Method::PUT, at("/name"), json!({ "name": "Mine" })),
        (Method::POST, at("/restore"), Value::Null),
    ]
}

/// Whoever may not edit the page hears the same of a version that is there as of one that is not. And one that is there
/// on another page, or on one in the trash, is as one that is not.
#[tokio::test]
async fn nobody_without_the_right_to_edit_learns_that_a_version_exists() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let draft = [paragraph("Deleted before anybody else was here")];
    let (hidden, forbidden) = (
        (404, ApiErrorCode::NotFound),
        (403, ApiErrorCode::Forbidden),
    );
    let reader = a.api_token(&stage.db, &a.member, TokenScope::Read).await?;
    for (who, page, expected) in [
        // They may comment.
        (&a.guest, pages.extended, forbidden),
        (&a.guest, pages.child, hidden),
        (&a.owner, pages.restricted, hidden),
        (&stage.world.outsider, pages.child, hidden),
        (&a.owner, pages.trashed, hidden),
    ] {
        let there = stage.older(page, &draft).await?;
        let list = (Method::GET, "/versions".to_owned(), Value::Null);
        let there = [vec![list.clone()], routes(there)].concat();
        let nowhere = [vec![list], routes(VersionId::generate())].concat();
        for (known, unknown) in there.into_iter().zip(nowhere) {
            let mut answers = Vec::new();
            for (method, rest, body) in [known, unknown] {
                let answer = stage.ask(who, method, (page, &rest), body).await?;
                assert_eq!(answer.refused_as()?, expected, "{} {rest}", who.email);
                answers.push(answer.body);
            }
            assert_eq!(answers[0], answers[1]);
        }
    }
    let there = stage.older(pages.root, &draft).await?;
    for (method, rest, body) in routes(there) {
        let by_program = stage.ask_with(&reader, method.clone(), (pages.root, &rest), body.clone());
        assert_eq!(by_program.await?.refused_as()?, forbidden, "{rest}");
        let elsewhere = stage.ask(&a.member, method, (pages.child, &rest), body);
        assert_eq!(elsewhere.await?.refused_as()?, hidden, "{rest}");
    }
    let named = "SELECT id::text FROM page_revision WHERE name IS NOT NULL OR cause <> 'auto'";
    assert!(stage.db.texts(named, &[]).await?.is_empty());
    stage.close().await
}

/// A page that was linked then can be called something else today, or be closed to the reader.
#[tokio::test]
async fn an_old_version_calls_pages_and_people_what_they_are_called_today() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let link = |page_id| Block::new(BlockContent::PageLink { page_id });
    let left = a.owner.id;
    let mention = Inline::Mention {
        id: None,
        user_id: left,
    };
    let version = [
        link(pages.root),
        link(pages.restricted),
        Block::new(BlockContent::Paragraph {
            text: vec![mention],
        }),
    ];
    let version = stage.older(pages.child, &version).await?;
    let rename = "UPDATE pages SET title = 'Renamed since' WHERE id = $1::uuid";
    stage.db.run(rename, &[&pages.root.0.to_string()]).await?;
    let secret = "UPDATE pages SET title = 'Only for one' WHERE id = $1::uuid";
    let page = pages.restricted.0.to_string();
    stage.db.run(secret, &[&page]).await?;
    let read = async |who| {
        let read = stage
            .version(who, pages.child, version, "/markdown")
            .await?;
        anyhow::Ok(serde_json::from_value::<VersionMarkdown>(read)?.markdown)
    };
    let mine = read(&a.member).await?;
    ensure!(
        mine.contains("Renamed since") && mine.contains("Only for one"),
        "{mine}"
    );
    let theirs = read(&a.admin).await?;
    ensure!(
        theirs.contains("Renamed since") && !theirs.contains("Only for one"),
        "{theirs}"
    );
    // As blocks they are ids, and whoever shows them looks for the titles.
    let blocks = stage
        .version(&a.admin, pages.child, version, "")
        .await?
        .to_string();
    ensure!(
        blocks.contains(&page) && !blocks.contains("Only for one"),
        "{blocks}"
    );
    stage.close().await
}

/// The picture was taken off the page long ago. Nothing cleans it up while the page is there.
#[tokio::test]
async fn a_file_that_only_an_old_version_shows_still_opens() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    let plan = b"%PDF-1.7\nThe old plan".as_slice();
    let file = bodies
        .file(page, "plan.pdf", ("application/pdf", plan))
        .await?;
    let block = Block::new(BlockContent::File {
        file_id: Some(file),
        name: "plan.pdf".to_owned(),
    });
    let version = stage.older(page, std::slice::from_ref(&block)).await?;
    let now = serde_json::to_string(&stage.blocks(page).await?)?;
    ensure!(!now.contains(&file.0.to_string()), "{now}");
    stage.app.state()?.db().clean_up().await;

    let read = stage.version(stage.member(), page, version, "").await?;
    let read: VersionBody = serde_json::from_value(read)?;
    let BlockContent::File {
        file_id: Some(shown),
        ..
    } = &read.blocks[0].content
    else {
        anyhow::bail!("{read:?}");
    };
    let open = async || {
        let rest = format!("/files/{}", shown.0);
        let got = stage.ask(stage.member(), Method::GET, (page, &rest), Value::Null);
        anyhow::Ok(got.await?.body)
    };
    assert_eq!(open().await?, plan);
    stage.restore(page, version).await?;
    let now = stage.blocks(page).await?.blocks;
    assert_eq!(now[0].content, block.content);
    assert_eq!(open().await?, plan);
    stage.close().await
}

#[tokio::test]
async fn a_version_is_compared_with_the_one_before_it_and_with_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let first = stage
        .older(page, &[paragraph("The first line"), paragraph("Milk")])
        .await?;
    for text in ["Eggs\n\nFlour\n", "Flour\n\nSugar\n"] {
        // A program replaces what is there, so that is kept.
        let write = stage.write(page, replace(text, Value::Null)).await?;
        assert_eq!(write.status, StatusCode::OK);
    }
    // The server may have kept the newest one by itself already.
    let mut versions = stage.versions(page).await?;
    versions.retain(|version| version.cause == VersionCause::BeforeReplace);
    let [third, second] = &versions[..] else {
        anyhow::bail!("not two: {versions:?}");
    };
    let said = async |version: VersionId, with: &str| {
        let rest = format!("/changes{with}");
        let changes = stage.version(stage.member(), page, version, &rest);
        let changes: VersionChanges = serde_json::from_value(changes.await?)?;
        let changes = changes.blocks.iter().map(|change| match change {
            BlockChange::Same { block } => format!("={}", text_of(&block.content)),
            BlockChange::Added { block } => format!("+{}", text_of(&block.content)),
            BlockChange::Removed { block } => format!("-{}", text_of(&block.content)),
            BlockChange::Moved { block } => format!(">{}", text_of(&block.content)),
            BlockChange::Changed { before, after } => {
                format!("{}~{}", text_of(&before.content), text_of(&after.content))
            }
        });
        anyhow::Ok(changes.collect::<Vec<_>>())
    };
    assert_eq!(said(first, "").await?, ["+The first line", "+Milk"]);
    assert_eq!(
        said(first, "?with=before").await?,
        ["+The first line", "+Milk"]
    );
    let expected = ["=The first line", "-Milk", "+The second line"];
    assert_eq!(said(second.id, "").await?, expected);
    let read = stage.version(stage.member(), page, third.id, "").await?;
    let read: VersionBody = serde_json::from_value(read)?;
    assert_eq!(texts(&read.blocks), ["Eggs", "Flour"]);
    assert_eq!(&read.version, third);
    let more = 9 - 29;
    assert_eq!(third.letters_more, Some(more));
    let expected = ["-Eggs", "=Flour", "+Sugar"];
    assert_eq!(said(third.id, "?with=now").await?, expected);
    let rest = format!("/versions/{}/changes?with=me", first.0);
    let wrong = stage.ask(stage.member(), Method::GET, (page, &rest), Value::Null);
    assert_eq!(wrong.await?.refused_as()?, (400, ApiErrorCode::BadRequest));
    stage.close().await
}

#[tokio::test]
async fn a_restore_keeps_what_was_there_and_can_be_undone() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.child);
    let mut draft = [paragraph("The draft"), paragraph("The first line")];
    for block in &mut draft {
        block.id = Some(BlockId::generate());
    }
    let version = stage.older(page, &draft).await?;
    let before = stage.lines(page).await?;
    // Somebody has the page open.
    let mut olga = stage.open(page, &a.owner, 7001).await?;

    let restored = stage.restore(page, version).await?;
    assert_eq!(restored.lost, []);
    let now = ["The draft", "The first line"];
    assert_eq!(stage.lines(page).await?, now);
    assert_eq!(stage.blocks(page).await?.version, restored.version);
    olga.until(|tab| tab.lines() == now).await?;
    let kept = restored.kept.context("nothing was kept")?;
    let versions = stage.versions(page).await?;
    let entry = versions
        .iter()
        .find(|it| it.id == kept)
        .context("not in the list")?;
    assert_eq!(entry.cause, VersionCause::BeforeRestore);

    // Once more changes nothing, and has nothing to keep.
    let again = stage.restore(page, version).await?;
    assert_eq!(again.kept, None);
    assert_eq!(stage.lines(page).await?, now);

    let undone = stage.restore(page, kept).await?;
    assert_ne!(undone.kept, Some(kept));
    assert_eq!(stage.lines(page).await?, before);
    olga.until(|tab| tab.lines() == before).await?;

    let log = uri(a, "/audit");
    let log = send(&stage.app, &a.owner, Method::GET, &log, Value::Null);
    let log: zettel_api::AuditPage = log.await?.json()?;
    let mut lines = log.entries.iter();
    let line = lines.find(|line| line.action == AuditAction::PageVersionRestored);
    let line = line.context("it is not in the log")?;
    let actor = line.actor.as_ref().context("by nobody")?;
    assert_eq!(actor.user_id, a.member.id);
    assert_eq!(line.subject, Some(page.0.to_string()));
    stage.close().await
}

/// What a version says and nobody can write any more is told, and the rest comes back.
#[tokio::test]
async fn what_cannot_come_back_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let unknown = BlockContent::Unsupported {
        name: "poll".to_owned(),
        text: "Soup or salad?".to_owned(),
    };
    let version = [Block::new(unknown), paragraph("Bread")];
    let version = stage.older(page, &version).await?;
    let restored = stage.restore(page, version).await?;
    assert_eq!(restored.lost, [MarkdownLoss::UnknownBlock]);
    assert_eq!(stage.lines(page).await?, ["Soup or salad?", "Bread"]);
    stage.close().await
}

/// A block that this version does not know stays what it is when it is still on the page. The version here is from
/// between a merge and its repair: two people made two kinds of one block, so two blocks have one id.
#[tokio::test]
async fn a_block_that_nobody_can_write_stays_when_a_version_comes_back() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Kitchen").await?;
    let line = |text: &str| Element::new("textBlock").with_child(TextRun::new(text));
    let canvas = Element::new("canvas").with_attribute("id", "b0");
    let nodes = vec![
        canvas.with_child(line("Floor plan")).into(),
        line("Bread").into(),
    ];
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    bodies.draw(page, nodes).await?;
    let unknown = stage.blocks(page).await?.blocks.swap_remove(0);
    ensure!(
        matches!(unknown.content, BlockContent::Unsupported { .. }),
        "{unknown:?}"
    );

    let mut version = [paragraph("Eggs"), unknown.clone(), paragraph("Milk")];
    version[0].id.clone_from(&unknown.id);
    let version = stage.older(page, &version).await?;
    let restored = stage.restore(page, version).await?;
    assert_eq!(restored.lost, []);
    let after = stage.blocks(page).await?.blocks;
    let [first, same, last] = after.as_slice() else {
        anyhow::bail!("{after:?}");
    };
    assert_eq!(texts(&[first.clone(), last.clone()]), ["Eggs", "Milk"]);
    assert_eq!(same, &unknown);
    assert_ne!(first.id, unknown.id);
    stage.close().await
}

/// A damaged page has a way back of its own. Until then its versions can be read.
#[tokio::test]
async fn a_damaged_page_shows_its_versions_and_takes_none_back() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.bodies.damaged;
    let versions = stage.versions(page).await?;
    let version = versions.first().context("no version")?.id;
    let read = stage.version(stage.member(), page, version, "").await?;
    let read: VersionBody = serde_json::from_value(read)?;
    assert_eq!(texts(&read.blocks), ["What was here"]);
    for (method, rest) in [
        (Method::GET, "/changes?with=now"),
        (Method::POST, "/restore"),
    ] {
        let rest = format!("/versions/{}{rest}", version.0);
        let answer = stage.ask(stage.member(), method, (page, &rest), Value::Null);
        refused(&answer.await?, ApiErrorCode::PageDamaged, "recovered")?;
    }
    stage.close().await
}

/// Whoever types while an old version comes back finds every word of theirs: in the page, or in the version that was
/// kept right before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_that_is_typed_meanwhile_is_lost_without_a_trace() -> Result<()> {
    const LINES: usize = 40;
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let version = stage.older(page, &[paragraph("The draft")]).await?;
    let mut olga = stage.open(page, &stage.world.a.owner, 7001).await?;
    let typing = async {
        for number in 0..LINES {
            olga.write(&format!("Line {number}.")).await?;
            olga.listen(Duration::from_millis(10 + 9 * (number as u64 % 4)))
                .await?;
        }
        olga.saved().await?;
        anyhow::Ok(olga)
    };
    let restoring = async {
        let mut kept = Vec::new();
        for _ in 0..5 {
            let rest = format!("/versions/{}/restore", version.0);
            let answer = stage
                .ask(stage.member(), Method::POST, (page, &rest), Value::Null)
                .await?;
            if answer.status == StatusCode::OK {
                kept.extend(answer.json::<RestoredVersion>()?.kept);
            } else {
                refused(&answer, ApiErrorCode::PageBusy, "")?;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        anyhow::Ok(kept)
    };
    let (mut olga, kept) = tokio::try_join!(typing, restoring)?;
    ensure!(!kept.is_empty(), "somebody was always faster");
    // However often it had to begin again because she typed.
    let versions = stage.versions(page).await?.into_iter();
    let before = versions.filter(|version| version.cause == VersionCause::BeforeRestore);
    let before: BTreeSet<_> = before.map(|version| version.id).collect();
    assert_eq!(
        before,
        kept.iter().copied().collect(),
        "one for each restore"
    );
    let now = stage.lines(page).await?;
    let mut found: Vec<String> = now.clone();
    for version in kept {
        let read = stage.version(stage.member(), page, version, "").await?;
        found.extend(texts(&serde_json::from_value::<VersionBody>(read)?.blocks));
    }
    for number in 0..LINES {
        let line = format!("Line {number}.");
        ensure!(found.contains(&line), "{line} is nowhere: {found:?}");
    }
    olga.until(|tab| tab.lines() == now).await?;
    stage.close().await
}

/// Or the history would tell of a replacement that never was.
#[tokio::test]
async fn what_is_refused_leaves_no_version() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let many = vec![Block::new(BlockContent::Divider); 20_001];
    let too_long = stage.older(page, &many).await?;
    stage.write(page, append("A line")).await?;
    let lines = stage.lines(page).await?;
    let poll = Block::new(BlockContent::Unsupported {
        name: "poll".into(),
        text: "Which day?".into(),
    });
    for (blocks, status, code) in [
        (
            vec![poll],
            StatusCode::BAD_REQUEST,
            ApiErrorCode::BadRequest,
        ),
        (
            many,
            StatusCode::PAYLOAD_TOO_LARGE,
            ApiErrorCode::PayloadTooLarge,
        ),
    ] {
        let body = json!({ "mode": "replace", "blocks": blocks, "expected": null });
        let answer = stage.write_blocks(page, body).await?;
        assert_eq!((answer.status, answer.error()?.code), (status, code));
    }
    let rest = format!("/versions/{}/restore", too_long.0);
    let restored = stage.ask(stage.member(), Method::POST, (page, &rest), Value::Null);
    let code = restored.await?.error()?.code;
    assert_eq!(code, ApiErrorCode::PayloadTooLarge);
    // The room keeps one of its own from time to time.
    for version in stage.versions(page).await? {
        let why = (version.cause, version.change);
        assert_eq!(why, (VersionCause::Auto, VersionChange::Edited));
    }
    assert_eq!(stage.lines(page).await?, lines);
    stage.close().await
}

/// The log says which program it was.
#[tokio::test]
async fn a_program_that_may_write_can_restore() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.child);
    let version = stage.older(page, &[paragraph("The draft")]).await?;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    stage.write(page, append("More")).await?;
    let rest = format!("/versions/{}/restore", version.0);
    let restored = stage.ask_with(&secret, Method::POST, (page, &rest), Value::Null);
    restored.await?.json::<RestoredVersion>()?;
    assert_eq!(stage.lines(page).await?, ["The draft"]);
    let log = "SELECT via || ' ' || (token_name IS NOT NULL) FROM audit_log WHERE action = 'page_version_restored'";
    assert_eq!(
        stage.db.texts(log, &[]).await?,
        [Some("rest true".to_owned())]
    );
    stage.close().await
}
