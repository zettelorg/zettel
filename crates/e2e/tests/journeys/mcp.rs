//! An AI assistant works in somebody's notes: directly at the server, and by way of `ztl mcp`.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ApiTokenId, PageId, TokenActivityPage, TokenScope,
    WorkspaceEvent,
};
use zettel_e2e::{Assistant, Fault, Member, Settings, Speaks, Stage, Told, Wire, shell, until};
use zettel_test_support::TestDb;
use zettel_test_support::shell::Shell;

/// How an assistant gets to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Directly(Speaks),
    ThroughZtl(Speaks),
}

const ALL: [Way; 4] = [
    Way::Directly(Speaks::Newest),
    Way::Directly(Speaks::Older),
    Way::ThroughZtl(Speaks::Newest),
    Way::ThroughZtl(Speaks::Older),
];
/// How it gets there matters, and what it speaks does not.
const BOTH: [Way; 2] = [
    Way::Directly(Speaks::Newest),
    Way::ThroughZtl(Speaks::Older),
];

/// An assistant, and the home folder of its `ztl` if it has one.
struct Desk {
    assistant: Assistant,
    _home: Option<Shell>,
}

impl Desk {
    async fn new(way: Way, server: &str, secret: &str) -> Result<Self> {
        let (assistant, home) = match way {
            Way::Directly(speaks) => (Assistant::connect(server, secret, speaks).await?, None),
            Way::ThroughZtl(speaks) => {
                let home = shell()?;
                let login = format!("login --server {server} --token-file -");
                let login = home.run_with(&login, secret).await?;
                ensure!(login.code == 0, "{login:?}");
                (Assistant::through_ztl(&home, speaks).await?, Some(home))
            }
        };
        Ok(Self {
            assistant,
            _home: home,
        })
    }

    async fn call(&self, tool: &'static str, arguments: Value) -> Result<Told> {
        self.assistant.call(tool, arguments).await
    }

    /// It had something to say about this, and now nobody answers it any more.
    async fn is_out(&self, why: &str) -> Result<()> {
        let told = self.call("list_page_tree", json!({})).await?;
        let Told::Nothing(said) = &told else {
            anyhow::bail!("it still gets {told:?}");
        };
        ensure!(said.contains(why), "not {why:?}: {said}");
        Ok(())
    }
}

fn rename(page: PageId, title: &str) -> Value {
    json!({ "page_id": page, "body": { "edit": "set_title", "title": title } })
}

/// The title of a page, as it is stored.
async fn title(stage: &Stage, page: PageId) -> Result<String> {
    let title = "SELECT title FROM pages WHERE id = $1::uuid";
    let title = stage.db.texts(title, &[&page.0.to_string()]).await?;
    title.into_iter().flatten().next().context("no such page")
}

#[tokio::test]
async fn nothing_changes_without_a_yes_to_what_it_is() -> Result<()> {
    for way in ALL {
        let done = changes_with_a_yes(way).await;
        done.with_context(|| format!("{way:?}"))?;
    }
    Ok(())
}

async fn changes_with_a_yes(way: Way) -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let member = stage.member(&a.member)?;
    let token = member.make_token("Claude", TokenScope::Full).await?;
    let desk = Desk::new(way, &stage.server.url(), token.secret.expose()).await?;
    let tools = desk.assistant.tools().await?;
    for tool in [
        "list_page_tree",
        "get_page",
        "change_page",
        "set_page_access",
    ] {
        assert!(tools.contains(&tool.to_owned()), "{tools:?}");
    }

    let tree = desk.call("list_page_tree", json!({})).await?;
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

    // It asks, and gets the line that its person reads.
    let owner = stage.member(&a.owner)?;
    let mut open = owner.listen().await?;
    let mut order = rename(budget, "Money");
    let asked = desk.call("change_page", order.clone()).await?;
    let (argument, line) = asked.line().context("no line")?;
    assert_eq!(line, "Read by 4 people: General / Plan / Budget");
    assert_eq!(title(&stage, budget).await?, "Budget");
    order[argument] = line.into();

    // While the person thinks about it, somebody gives the page above another name.
    let plan = stage.pages.root;
    let meanwhile = zettel_api::PageEdit::SetTitle {
        title: zettel_e2e::typed("Plans")?,
        expected: None,
    };
    let meanwhile = owner.call("change_page", &[&plan]).body(&meanwhile);
    meanwhile.get::<zettel_api::Page>().await?;
    let page_ids = vec![plan];
    open.hears(WorkspaceEvent::PagesChanged { page_ids })
        .await?;
    let late = desk.call("change_page", order.clone()).await?;
    let (argument, line) = late.line().context("it was done")?;
    assert_eq!(line, "Read by 4 people: General / Plans / Budget");
    assert_eq!(title(&stage, budget).await?, "Budget");

    // The yes to the new line. The owner, who has the page open, hears of this one and of no other.
    order[argument] = line.into();
    let done = desk.call("change_page", order).await?;
    assert_eq!(done.code(), "done", "{done:?}");
    let page_ids = vec![budget];
    open.hears(WorkspaceEvent::PagesChanged { page_ids })
        .await?;
    assert!(owner.titles().await?.contains(&"Money".to_owned()));

    // Sharing has a line of its own.
    let share = json!({
        "page_id": stage.pages.restricted,
        "grantee": { "kind": "user", "user_id": a.guest.id },
        "change": { "change": "set", "level": "view" },
    });
    let guest = stage.member(&a.guest)?;
    let mut waiting = guest.listen().await?;
    let asked = desk.call("set_page_access", share.clone()).await?;
    let (argument, line) = asked.line().context("no line")?;
    assert_eq!(argument, "consequence");
    assert!(
        line.starts_with("guest-a (guest, guest-a@example.org) will"),
        "{line}"
    );
    assert!(!guest.titles().await?.contains(&"Salaries".to_owned()));
    let shared = desk
        .assistant
        .call_with_a_yes("set_page_access", share)
        .await?;
    assert_eq!(shared.code(), "done", "{shared:?}");
    waiting.next().await?;
    assert!(guest.titles().await?.contains(&"Salaries".to_owned()));
    stage.end().await
}

/// What somebody is told afterwards about one of their tokens, newest first.
async fn tried(member: &Member, token: ApiTokenId) -> Result<Vec<(String, ActivityOutcome, u32)>> {
    let page: TokenActivityPage = member.call("list_token_activity", &[]).get().await?;
    let lines = page
        .entries
        .into_iter()
        .filter(|line| line.token_id == token);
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
    let trashed = script.call("trash_page", &[&page]).done().await;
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
    let done = writes
        .call_with_a_yes("change_page", rename(page, "Money"))
        .await?;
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
        // Its person has said yes already.
        let order = with_a_yes(&revoked, rename(page, "Too late")).await?;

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
        let still = desk.call("list_page_tree", json!({})).await?;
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

/// Whoever is told that a change failed does it again, and then it is there twice.
#[tokio::test]
async fn an_answer_that_got_lost_is_told_as_unknown() -> Result<()> {
    let db = TestDb::new().await?;
    let postgres = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(postgres.address()))?;
    let address = settings.address();
    let network = Wire::to((address.ip(), address.port())).await?;
    let url = format!("http://{}", network.address());
    let settings = settings.set("ZETTEL_PUBLIC_URL", &url);
    let stage = Stage::with(db, &settings).await?;
    let member = stage.member(&stage.world.a.member)?;
    let token = member.make_token("Claude", TokenScope::Write).await?;
    let page = stage.pages.child;
    for (number, way) in ALL.into_iter().enumerate() {
        let desk = Desk::new(way, &url, token.secret.expose()).await?;
        // Between the server and Postgres.
        for (fault, is_stored) in [(Fault::CommitLost, false), (Fault::CommitUnanswered, true)] {
            let new = format!("{fault:?} {number}");
            let order = with_a_yes(&desk, rename(page, &new)).await?;
            let before = title(&stage, page).await?;
            postgres.set(fault);
            let told = desk.call("change_page", order).await?;
            assert_eq!(told.code(), "outcome_unknown", "{way:?}: {told:?}");
            let expected = if is_stored { new } else { before };
            assert_eq!(title(&stage, page).await?, expected, "{way:?}");
        }
        // Between the assistant and the server.
        let new = format!("cut {number}");
        let order = with_a_yes(&desk, rename(page, &new)).await?;
        network.set(Fault::CutAnswer(30));
        let told = desk.call("change_page", order).await?;
        let Told::Nothing(said) = &told else {
            panic!("{way:?}: {told:?}");
        };
        assert_eq!(title(&stage, page).await?, new, "{way:?}");
        if let Way::ThroughZtl(_) = way {
            assert!(said.contains("may have been done"), "{said}");
        }
    }
    stage.end().await
}

/// The same call with the line that it needs.
async fn with_a_yes(desk: &Desk, mut order: Value) -> Result<Value> {
    let asked = desk.call("change_page", order.clone()).await?;
    let (argument, line) = asked.line().with_context(|| format!("{asked:?}"))?;
    order[argument] = line.into();
    Ok(order)
}
