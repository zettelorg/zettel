//! An AI assistant works in somebody's notes: directly at the server, and by way of `ztl mcp`.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ApiTokenId, Page, PageId, TokenActivityPage, TokenScope,
    WorkspaceEvent,
};
use zettel_e2e::{Assistant, Commit, Member, Settings, Speaks, Stage, Told, Wire, shell, until};
use zettel_test_support::{TestDb, until_equal};

use crate::desk::{ALL, BOTH, Desk, Way};

fn rename(page: PageId, title: &str) -> Value {
    json!({ "page_id": page, "title": title })
}

/// The title of a page, as it is stored.
async fn title(stage: &Stage, page: PageId) -> Result<String> {
    let title = "SELECT title FROM pages WHERE id = $1::uuid";
    let title = stage.db.texts(title, &[&page.0.to_string()]).await?;
    title.into_iter().flatten().next().context("no such page")
}

#[tokio::test]
async fn an_assistant_changes_a_thing_with_one_call() -> Result<()> {
    for way in ALL {
        let done = changes(way).await;
        done.with_context(|| format!("{way:?}"))?;
    }
    Ok(())
}

async fn changes(way: Way) -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let member = stage.member(&a.member)?;
    let token = member.make_token("Claude", TokenScope::Full).await?;
    let desk = Desk::new(way, &stage.server.url(), token.secret.expose()).await?;
    let tools = desk.assistant.tools().await?;
    for tool in [
        "get_page_tree",
        "get_page",
        "change_page",
        "set_page_access",
    ] {
        assert!(tools.contains(&tool.to_owned()), "{tools:?}");
    }

    let tree = desk.call("get_page_tree", json!({})).await?;
    let Told::Done(tree) = tree else {
        anyhow::bail!("{tree:?}");
    };
    let tree = tree.to_string();
    assert!(
        tree.contains("Budget") && !tree.contains("Left behind"),
        "{tree}"
    );
    let budget = stage.pages.child;
    let read = desk.call("get_page", json!({ "page_id": budget })).await?;
    assert!(matches!(&read, Told::Done(page) if page.to_string().contains("Budget")));
    let hidden = json!({ "page_id": stage.pages.orphaned });
    let hidden = desk.call("get_page", hidden).await?;
    assert_eq!(hidden.code(), "not_found", "{hidden:?}");

    // The owner, who has the page open, hears of it.
    let owner = stage.member(&a.owner)?;
    let mut open = owner.listen().await?;
    let done = desk.call("change_page", rename(budget, "Money")).await?;
    assert_eq!(done.code(), "done", "{done:?}");
    let page_ids = vec![budget];
    open.hears(WorkspaceEvent::PagesChanged { page_ids })
        .await?;
    assert_eq!(title(&stage, budget).await?, "Money");
    assert!(owner.titles().await?.contains(&"Money".to_owned()));

    write_and_attach(&desk, budget).await?;
    undo(&desk, budget).await?;
    assert_eq!(title(&stage, budget).await?, "Budget");
    comment_on_words(&desk, budget).await?;

    let share = json!({
        "page_id": stage.pages.restricted,
        "email": a.guest.email,
        "level": "view",
    });
    let guest = stage.member(&a.guest)?;
    let mut waiting = guest.listen().await?;
    assert!(!guest.titles().await?.contains(&"Salaries".to_owned()));
    let shared = desk.call("set_page_access", share).await?;
    assert_eq!(shared.code(), "done", "{shared:?}");
    waiting.next().await?;
    assert!(guest.titles().await?.contains(&"Salaries".to_owned()));
    stage.end().await
}

async fn done(desk: &Desk, tool: &'static str, arguments: Value) -> Result<Value> {
    match desk.call(tool, arguments).await? {
        Told::Done(answer) => Ok(answer),
        told => anyhow::bail!("{tool}: {told:?}"),
    }
}

/// What an answer says about before is all that it takes to go back there.
async fn undo(desk: &Desk, page: PageId) -> Result<()> {
    let text = async || {
        let mut read = done(desk, "read_page", json!({ "page_id": page })).await?;
        anyhow::Ok(read["markdown"].take())
    };
    let before = text().await?;
    let all = json!({ "page_id": page, "mode": "replace", "markdown": "Nothing" });
    let written = done(desk, "write_page", all).await?;
    ensure!(text().await? != before, "{written}");
    let version = json!({ "page_id": page, "version_id": written["undo_version_id"] });
    // The usual list does not have this one.
    let restore = json!({ "name": "restore_version", "arguments": version });
    done(desk, "run_tool", restore).await?;
    ensure!(text().await? == before, "the text is not back");

    let change = json!({ "page_id": page, "title": "Budget", "icon": "\u{1f4b0}" });
    let mut was = done(desk, "change_page", change).await?["was"].take();
    let expected = json!({ "title": "Money", "icon": "", "expected_titles": ["Budget"], "expected_icon": "\u{1f4b0}" });
    ensure!(was == expected, "{was}");
    was["page_id"] = json!(page);
    // The icon goes with what it was, and the title is the one that the page had first.
    was["title"] = json!("Budget");
    done(desk, "change_page", was).await?;
    Ok(())
}

/// A comment about words that it only quotes, and an answer to that, each in one call.
async fn comment_on_words(desk: &Desk, below: PageId) -> Result<()> {
    let page = json!({ "parent_page_id": below, "title": "Sailing", "markdown": "We leave **next Tuesday**." });
    let Told::Done(made) = desk.call("create_page", page).await? else {
        anyhow::bail!("there is no page");
    };
    let page = &made["id"];
    let asks =
        json!({ "page_id": page, "quote": "leave next Tuesday", "markdown": "Is that *sure*?" });
    let asked = desk.call("add_comment", asks).await?;
    let Told::Done(asked) = asked else {
        anyhow::bail!("{asked:?}");
    };
    let thread = &asked["thread_id"];
    let answer = json!({ "page_id": page, "thread_id": thread, "markdown": "It is." });
    let answered = desk.call("add_comment", answer).await?;
    assert_eq!(answered.code(), "done", "{answered:?}");
    let read = json!({ "page_id": page, "thread_id": thread });
    let read = desk.call("get_thread", read).await?;
    let Told::Done(read) = read else {
        anyhow::bail!("{read:?}");
    };
    assert_eq!(read["thread"]["anchor"]["kind"], "text", "{read}");
    let said = read["items"].as_array().into_iter().flatten();
    // Once each, and not as the pieces of its line as well. A text is stored as what it says, and is written the way in
    // which this server writes Markdown.
    let said: Vec<_> = said
        .filter(|it| it["said"]["text"].is_null())
        .map(|it| &it["said"]["markdown"])
        .collect();
    assert_eq!(said, ["Is that _sure_?", "It is."]);
    let nowhere = json!({ "page_id": page, "quote": "arrive", "markdown": "?" });
    let nowhere = desk.call("add_comment", nowhere).await?;
    assert_eq!(nowhere.code(), "bad_request", "{nowhere:?}");
    Ok(())
}

/// A page with its text, and a file on it, each in one call. Also by way of `ztl mcp`, which passes
/// on whatever length a message has.
async fn write_and_attach(desk: &Desk, below: PageId) -> Result<()> {
    let text = format!("{}\n", "A line about money. ".repeat(500).trim_end());
    // The title is on the page once, though the assistant says it in the text as well.
    let markdown = format!("# Costs\n\n{text}");
    let page = json!({ "parent_page_id": below, "title": "Costs", "markdown": markdown });
    let made = desk.call("create_page", page).await?;
    let Told::Done(made) = made else {
        anyhow::bail!("{made:?}");
    };
    let page = &made["id"];
    let read = desk.call("read_page", json!({ "page_id": page })).await?;
    assert!(
        matches!(&read, Told::Done(read) if read["markdown"] == text),
        "{read:?}"
    );
    // `hellohellohello`, many times.
    let file = "aGVsbG9oZWxsb2hlbGxv".repeat(6_000);
    let upload = json!({ "page_id": page, "name": "hello.txt", "content": file });
    let stored = desk.call("upload_file", upload).await?;
    let size = 15 * 6_000;
    assert!(
        matches!(&stored, Told::Done(file) if file["size_bytes"] == size),
        "{stored:?}"
    );
    Ok(())
}

/// What somebody is told afterwards about one of their tokens, newest first.
async fn tried(member: &Member, token: ApiTokenId) -> Result<Vec<(String, ActivityOutcome, u32)>> {
    let page: TokenActivityPage = member.call("list_token_activity", &[]).get().await?;
    let lines = page.items.into_iter().filter(|line| line.token_id == token);
    Ok(lines
        .map(|line| (line.operation, line.outcome, line.attempts))
        .collect())
}

/// A program that tries what its token may not do changes nothing, and its owner sees that it tried: once
/// for each way in, however often.
#[tokio::test]
async fn what_an_assistant_may_not_do_is_shown_to_whoever_made_its_token() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.member(&stage.world.a.member)?;
    let token = member.make_token("Reader", TokenScope::Read).await?;
    let page = stage.pages.child;
    let url = stage.server.url();
    for way in BOTH {
        let desk = Desk::new(way, &url, token.secret.expose()).await?;
        for _ in 0..3 {
            let told = desk.call("change_page", rename(page, "Mine now")).await?;
            assert_eq!(told.code(), "forbidden", "{way:?}: {told:?}");
        }
    }
    // The same without an assistant, as a script does it.
    let program = zettel_e2e::Person::program(&url, token.secret.expose())?;
    let script = program.member_of(stage.world.a.id);
    let trashed = script.call("trash_page", &[&page]).get::<Page>().await;
    assert_eq!(zettel_e2e::refused(trashed)?, ApiErrorCode::Forbidden);
    assert_eq!(title(&stage, page).await?, "Budget");

    let forbidden = ActivityOutcome::Refused {
        code: ApiErrorCode::Forbidden,
    };
    let wanted = [
        ("trash_page".to_owned(), forbidden, 1),
        ("change_page".to_owned(), forbidden, 6),
    ];
    let mut found = Vec::new();
    let counted = until("six attempts in one line, and one in another", async || {
        found = tried(&member, token.token.id).await?;
        Ok(found == wanted)
    });
    counted.await.with_context(|| format!("{found:?}"))?;
    // Nobody else sees it, an owner of the workspace included.
    let owner = stage.member(&stage.world.a.owner)?;
    assert_eq!(tried(&owner, token.token.id).await?, []);
    stage.end().await
}

/// Two programs, one after the other, with `ztl` in one home folder: the second one gets a profile of its
/// own, and never the token of the first by signing in over it.
#[tokio::test]
async fn a_second_program_does_not_take_over_the_first() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.member(&stage.world.a.member)?;
    let reader = member.make_token("Reader", TokenScope::Read).await?;
    let writer = member.make_token("Writer", TokenScope::Write).await?;
    let (url, page) = (stage.server.url(), stage.pages.child);
    let home = shell()?;
    let login = |profile: &str| format!("login --profile {profile} --server {url} --token-file -");
    let first = home
        .run_with(&login("reader"), reader.secret.expose())
        .await?;
    ensure!(first.code == 0, "{first:?}");

    // The line of the first program once more, with the token of the second: nothing is kept.
    let over = home
        .run_with(&login("reader"), writer.secret.expose())
        .await?;
    ensure!(over.code == 2, "{over:?}");
    assert!(
        over.err.contains("keeps another token: Reader") && over.err.contains("--replace"),
        "{over:?}"
    );
    let second = home
        .run_with(&login("writer"), writer.secret.expose())
        .await?;
    ensure!(second.code == 0, "{second:?}");

    // Each goes on with its own token and what that may do.
    let speaks = Speaks::Newest;
    let reads = Assistant::through_ztl_as(&home, "reader", speaks).await?;
    let writes = Assistant::through_ztl_as(&home, "writer", speaks).await?;
    let told = reads.call("change_page", rename(page, "Mine now")).await?;
    assert_eq!(told.code(), "forbidden", "{told:?}");
    let done = writes.call("change_page", rename(page, "Money")).await?;
    assert_eq!(done.code(), "done", "{done:?}");
    assert_eq!(title(&stage, page).await?, "Money");
    // Revoking the second one stops the second one only.
    member
        .call("revoke_token", &[&writer.token.id])
        .done()
        .await?;
    let read = reads.call("get_page", json!({ "page_id": page })).await?;
    assert_eq!(read.code(), "done", "{read:?}");
    stage.end().await
}

/// What each of the two says to somebody without a valid token.
fn signed_out(way: Way) -> &'static str {
    match way {
        Way::Directly(_) => "Bearer realm=\"zettel\"",
        Way::ThroughZtl(_) => "unauthenticated",
    }
}

#[tokio::test]
async fn an_assistant_is_out_as_soon_as_its_token_is() -> Result<()> {
    for way in BOTH {
        let stage = Stage::new().await?;
        let (member, owner) = (
            stage.member(&stage.world.a.member)?,
            stage.member(&stage.world.a.owner)?,
        );
        let token = member.make_token("Claude", TokenScope::Write).await?;
        let other = member.make_token("Codex", TokenScope::Write).await?;
        let url = stage.server.url();
        let revoked = Desk::new(way, &url, token.secret.expose()).await?;
        let removed = Desk::new(way, &url, other.secret.expose()).await?;
        let page = stage.pages.child;
        let order = rename(page, "Too late");

        member
            .call("revoke_token", &[&token.token.id])
            .done()
            .await?;
        revoked.is_out(signed_out(way)).await?;
        // The other one goes on, until its person is no longer a member.
        let still = removed.call("get_page", json!({ "page_id": page })).await?;
        assert_eq!(still.code(), "done", "{still:?}");
        let gone = &stage.world.a.member.id;
        owner.call("remove_member", &[gone]).done().await?;
        removed.is_out(signed_out(way)).await?;
        for desk in [&revoked, &removed] {
            let told = desk.call("change_page", order.clone()).await?;
            assert!(matches!(told, Told::Nothing(_)), "{told:?}");
        }
        assert_eq!(title(&stage, page).await?, "Budget");
        stage.end().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_server_can_do_without_assistants() -> Result<()> {
    for (way, why) in BOTH.into_iter().zip(["404", "its ZETTEL_MCP is off"]) {
        let mut stage = Stage::new().await?;
        let member = stage.member(&stage.world.a.member)?;
        let token = member.make_token("Claude", TokenScope::Read).await?;
        let secret = token.secret.expose();
        let desk = Desk::new(way, &stage.server.url(), secret).await?;
        let still = desk.call("get_page_tree", json!({})).await?;
        assert_eq!(still.code(), "done", "{still:?}");

        let settings = stage.server.settings().clone().set("ZETTEL_MCP", "off");
        stage.server.terminate()?;
        stage.server.ends().await?;
        stage.server = settings.start().await?;
        desk.is_out(why).await?;
        // The same token is as good as before for everything else.
        let program = zettel_e2e::Person::program(stage.server.url(), secret)?;
        program.member_of(stage.world.a.id).tree().await?;
        stage.end().await?;
    }
    Ok(())
}

/// A server that reaches Postgres by way of the wire.
async fn stage_on_a_wire() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let postgres = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(postgres.address()))?;
    Ok((Stage::with(db, &settings).await?, postgres))
}

/// Waits until the owner of a token is told of exactly these calls, the newest first. Each is one line, however often the
/// server had to send its change, and says that it was made.
async fn expect_done(member: &Member, token: ApiTokenId, calls: &[&str]) -> Result<()> {
    let line = |call: &&str| ((*call).to_owned(), ActivityOutcome::Done, 1);
    let expected: Vec<_> = calls.iter().map(line).collect();
    until_equal("each call is one line", &expected, async || {
        tried(member, token).await
    })
    .await
}

/// Whoever is told that nobody knows does it again, and then it is there twice. So the server finds out by itself:
/// it sends the change again under the same name, which is made now or was made before.
#[tokio::test]
async fn a_change_whose_commit_got_lost_is_made_once_and_told_as_done() -> Result<()> {
    let (stage, postgres) = stage_on_a_wire().await?;
    let member = stage.member(&stage.world.a.member)?;
    let token = member.make_token("Claude", TokenScope::Write).await?;
    let space = stage.pages.team.id;
    let mut calls = Vec::new();
    for (number, way) in ALL.into_iter().enumerate() {
        let desk = Desk::new(way, &stage.server.url(), token.secret.expose()).await?;
        for commit in [Commit::Lost, Commit::Unanswered] {
            let new = format!("{commit:?} {number}");
            // Of the transaction that stores the title, and of no other that happens to end now.
            postgres.set(commit.of(&new));
            let told = desk.call("create_page", json!({ "space_id": space, "title": new }));
            let Told::Done(told) = told.await? else {
                anyhow::bail!("{way:?}: {commit:?} is not told as done");
            };
            let id = told.pointer("/id").or(told.pointer("/made/page_id"));
            let pages = "SELECT id::text FROM pages WHERE title = $1";
            let pages = stage.db.texts(pages, &[&new]).await?;
            let made = id.and_then(Value::as_str).map(str::to_owned);
            assert!(made.is_some(), "{way:?}: {told}");
            assert_eq!(pages, [made], "{way:?}: {told}");

            // Text goes another way: through the room of its page, which stores it with what others type.
            let line = format!("A line that was {commit:?} by {number}");
            postgres.set(commit.of(&line));
            let write = json!({ "page_id": id, "mode": "append", "markdown": line });
            let told = desk.call("write_page", write).await?;
            assert_eq!(told.code(), "done", "{way:?}: {commit:?}: {told:?}");
            postgres.has_failed().await?;
            let read = desk.call("read_page", json!({ "page_id": id })).await?;
            let Told::Done(read) = read else {
                anyhow::bail!("{read:?}");
            };
            assert_eq!(read["markdown"], format!("{line}\n"), "{way:?}: {told:?}");
            calls.extend(["create_page", "write_page"]);
        }
    }
    calls.reverse();
    expect_done(&member, token.token.id, &calls).await?;
    stage.end().await
}

/// The database stores a page and then stays away for longer than a call may take. Whatever the later tries came to, the
/// model hears that nobody knows, and not that nothing was made: it would make a second one.
#[tokio::test]
async fn a_change_that_may_be_stored_is_never_told_as_not_made() -> Result<()> {
    let (stage, mut postgres) = stage_on_a_wire().await?;
    let member = stage.member(&stage.world.a.member)?;
    let token = member.make_token("Claude", TokenScope::Write).await?;
    let way = Way::Directly(Speaks::Newest);
    let desk = Desk::new(way, &stage.server.url(), token.secret.expose()).await?;
    let new = "Stored and not told";
    postgres.set(Commit::Unanswered.of(new));
    let page = json!({ "space_id": stage.pages.team.id, "title": new });
    let goes_away = async {
        postgres.has_failed().await?;
        // Every connection goes through this test, so the next try gets nowhere until this has happened.
        postgres.cut().await;
        anyhow::Ok(())
    };
    let (told, gone) = tokio::join!(desk.call("create_page", page), goes_away);
    gone?;
    assert_eq!(told?.code(), "outcome_unknown");

    postgres.mend().await?;
    let pages = "SELECT id::text FROM pages WHERE title = $1";
    assert_eq!(stage.db.texts(pages, &[new]).await?.len(), 1);
    // Its owner is told what became of it, as soon as the server has the database again.
    until("the server has the database again", async || {
        Ok(member.titles().await.is_ok())
    })
    .await?;
    expect_done(&member, token.token.id, &["create_page"]).await?;
    stage.end().await
}
