//! The text of pages: typed at a browser, replaced by a program, damaged on the disk and recovered, and deleted by
//! somebody who had not seen it.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, Block, BlockContent, BodyWrite, Inline, KeptVersion, LastGoodBody, MarkdownBody,
    PageId, PageList, RecoverBody, RecoveredBody, RenameVersion, VersionCause, VersionList,
    WriteBody, WrittenBody,
};
use zettel_e2e::{CallError, Stage, shipped, typed, until};
use zettel_test_support::fixtures::{Actor, paragraph};
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient};

/// Where a page of the first workspace is.
fn at(stage: &Stage, page: PageId) -> Address {
    Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page,
    }
}

/// Somebody opens a page in a tab of their own, types these lines, each above the one before, and closes the tab
/// when they are saved.
async fn type_lines(
    stage: &Stage,
    page: PageId,
    who: &Actor,
    tab: u32,
    lines: &[&str],
) -> Result<()> {
    let mut open = PageClient::open(at(stage, page), who, Browser::new(tab)?).await?;
    for line in lines.iter().rev() {
        open.write(line).await?;
    }
    open.saved().await
}

fn words(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    }
}

/// The plan as the owner writes it down: a line, and one that mentions the guest and links to another page.
fn plan(stage: &Stage) -> Vec<Block> {
    let ask = vec![
        words("Ask "),
        Inline::Mention {
            id: None,
            user_id: stage.world.a.guest.id,
        },
        words(" about the boat. More of it is in "),
        Inline::PageLink {
            page_id: stage.pages.extended,
        },
    ];
    vec![
        paragraph(shipped::PLAN),
        Block::new(BlockContent::Paragraph { text: ask }),
    ]
}

/// The member types a plan and a budget. The owner replaces the plan, and gives what was there before a name.
pub(crate) async fn write(stage: &Stage) -> Result<()> {
    let (a, pages) = (&stage.world.a, &stage.pages);
    type_lines(stage, pages.root, &a.member, 1, &shipped::FIRST_PLAN).await?;
    type_lines(stage, pages.child, &a.member, 2, &shipped::BUDGET).await?;
    let owner = stage.member(&a.owner)?;
    let all = WriteBody::from(BodyWrite::Replace {
        blocks: plan(stage),
        expected: None,
    });
    let write = owner.call("write_page_blocks", &[&pages.root]).body(&all);
    write.get::<WrittenBody>().await?;
    let kept = owner.call("list_versions", &[&pages.root]);
    let kept = kept.get::<VersionList>().await?.items;
    let mut kept = kept.iter();
    let before = kept.find(|version| version.cause == VersionCause::BeforeReplace);
    let before = before.context("nothing was kept of the first plan")?.id;
    let name = RenameVersion {
        name: typed(shipped::VERSION)?,
    };
    let rename = owner.call("rename_version", &[&pages.root, &before]);
    rename.body(&name).get::<KeptVersion>().await?;
    // What is made of a text in the background: its words to search for, and its links.
    until("the page that the plan links to knows of it", async || {
        let linked = owner.call("list_page_backlinks", &[&pages.extended]);
        let linked = linked.get::<PageList>().await?.items;
        Ok(linked.iter().any(|page| page.id == pages.root))
    })
    .await?;
    // It is the last text of the budget that can be read, once its document is damaged.
    let made = "SELECT page_id::text FROM page_projection WHERE page_id = $1::uuid";
    let budget = pages.child.0.to_string();
    until("the text of the budget is made", async || {
        Ok(!stage.db.texts(made, &[&budget]).await?.is_empty())
    })
    .await
}

/// Nothing but the disk can damage a page, so nothing but SQL can stand for it: the document of the budget and
/// every entry of its log are other bytes from now on, and what was made of them counts as old.
const DAMAGE: [&str; 3] = [
    "UPDATE page_doc SET snapshot = 'something else' WHERE page_id = $1::uuid",
    "UPDATE page_doc_update SET data = 'something else' WHERE page_id = $1::uuid",
    "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1::uuid",
];

/// Breaks what is stored of the budget. The server is off.
pub(crate) async fn damage(stage: &Stage) -> Result<()> {
    let page = stage.pages.child.0.to_string();
    for sql in DAMAGE {
        ensure!(
            stage.db.run(sql, &[&page]).await? > 0,
            "it changed nothing: {sql}"
        );
    }
    Ok(())
}

/// The member finds the budget damaged, and has it begin again with the last text that could be read. The
/// document that nobody can read is kept beside it.
pub(crate) async fn recover(stage: &Stage) -> Result<()> {
    let page = stage.pages.child;
    let member = stage.member(&stage.world.a.member)?;
    until("the server has found the damage", async || {
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        match read.await {
            Ok(_) => Ok(false),
            Err(CallError::Refused(body)) => Ok(body.code == ApiErrorCode::PageDamaged),
            Err(other) => Err(other.into()),
        }
    })
    .await?;
    let left = member.call("get_page_recovery", &[&page]);
    let left: LastGoodBody = left.get().await?;
    ensure!(left.blocks.len() == shipped::BUDGET.len(), "{left:?}");
    let from = Some(left.version);
    let recover = member.call("recover_page", &[&page]);
    let recover = recover.body(&RecoverBody { from });
    recover.get::<RecoveredBody>().await?;
    Ok(())
}

/// The admin types into the first line of the minutes while the member's laptop sleeps. It wakes up and deletes
/// that line, with words that the member never saw. The server notes them, to put them back ten seconds later, and
/// is killed before that with both tabs open: the note is what it leaves.
pub(crate) async fn end_with_unseen_words(stage: &mut Stage) -> Result<()> {
    let (a, page) = (&stage.world.a, at(stage, stage.pages.shared));
    let mut hers = PageClient::open(page, &a.admin, Browser::new(3)?).await?;
    hers.write("We meet on Friday").await?;
    hers.saved().await?;
    let his = PageClient::open(page, &a.member, Browser::new(4)?).await?;
    let mut asleep = his.browser;
    drop(his.stream);
    hers.browser.type_into_first(shipped::UNSEEN)?;
    hers.send_all().await?;
    hers.saved().await?;
    asleep.delete_first()?;
    let mut his = PageClient::open(page, &a.member, asleep).await?;
    his.saved().await?;
    let notes = "SELECT client_id::text FROM page_doc_unseen";
    let notes = stage.db.texts(notes, &[]).await?;
    ensure!(notes.len() == 1, "the words are back already: {notes:?}");
    stage.server.kill().await
}
