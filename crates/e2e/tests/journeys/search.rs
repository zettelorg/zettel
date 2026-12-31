//! Finding a page by what is on it, from the letter that somebody types to the row that somebody else sees.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    AccessChanged, IndexProgress, IndexState, Page, PageId, SearchIndexInfo, SearchRequest,
    SearchResponse, Tag, TokenScope, Typing,
};
use zettel_e2e::{Assistant, Member, Speaks, Stage, Told, typed, until};
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient};

use crate::command_line::{json as answer_of, sign_in};
use crate::writing::WORDS;

fn at(stage: &Stage, page: PageId) -> Address {
    Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page,
    }
}

async fn search(who: &Member, text: &str) -> Result<SearchResponse> {
    let request = SearchRequest {
        text: typed(text)?,
        typing: Typing::InProgress,
        ..SearchRequest::default()
    };
    Ok(who.call("search_pages", &[]).body(&request).get().await?)
}

async fn finds(who: &Member, text: &str) -> Result<Vec<PageId>> {
    let found = search(who, text).await?;
    Ok(found.items.iter().map(|hit| hit.id).collect())
}

/// Until `who` finds just this page with these words.
async fn until_found(who: &Member, text: &str, page: PageId) -> Result<()> {
    until(text, async || Ok(finds(who, text).await? == [page])).await
}

/// Everything that the database has can be found, as the server says.
async fn until_whole(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    until("the index is whole", async || {
        let state = owner.call("get_search_state", &[]);
        let state: SearchIndexInfo = state.get().await?;
        Ok(state.state == IndexProgress::Ready)
    })
    .await
}

/// Mia types, and Olga finds it: at a browser, at a shell and with an assistant. The page is taken away from
/// her while she looks at it.
#[tokio::test]
async fn what_somebody_types_is_found_by_others_until_it_is_taken_away() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let page = stage.pages.root;
    let (owner, admin) = (stage.member(&a.owner)?, stage.member(&a.admin)?);
    let guest = stage.member(&a.guest)?;
    assert_eq!(finds(&admin, "quince").await?, []);
    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(7)?).await?;
    mia.write("The quince tree needs pruning in February.")
        .await?;
    mia.saved().await?;
    until_found(&admin, "quince", page).await?;
    // More of it, while the index is open.
    mia.write("Ask about the medlar as well.").await?;
    until_found(&admin, "medlar", page).await?;

    let answer = search(&admin, "quinces").await?;
    let hit = answer.items.first().context("nothing found")?;
    let url = format!("{}/w/a/p/{}", stage.server.url(), page.0.simple());
    assert_eq!(hit.url, url);

    let shell = sign_in(&stage.server, &a.owner.email, "a").await?;
    let at_shell: SearchResponse = answer_of(&shell, "pages search --text quince").await?;
    assert_eq!(at_shell.items.first().map(|hit| hit.id), Some(page));
    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Read).await?;
    let assistant = Assistant::connect(&stage.server.url(), &secret, Speaks::Newest).await?;
    let asked = json!({ "text": "quince" });
    let Told::Done(told) = assistant.call("search_pages", asked).await? else {
        anyhow::bail!("the assistant was refused");
    };
    let told = &told["items"][0];
    ensure!(
        told["title"] == "Plan" && told["url"] == url.as_str() && told["page"].is_null(),
        "{told}"
    );

    assert_eq!(finds(&guest, "quince").await?, []);
    let restrict = owner.call("restrict_page", &[&page]);
    let only_me = json!({ "keep": "only_me" });
    restrict.body(&only_me).get::<AccessChanged>().await?;
    let after = search(&admin, "quince").await?;
    assert_eq!(
        (after.items.len(), after.next, after.read_as.len()),
        (0, None, 0)
    );
    assert_eq!(search(&admin, "quinse").await?.read_as, []);
    until_found(&owner, "quince", page).await?;
    stage.end().await
}

/// Killed at any moment, the server finds everything after its next start.
#[tokio::test]
async fn a_server_that_is_killed_while_it_reads_misses_nothing() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.world.a.owner.clone();
    let list = stage.pages.team.list.0.to_string();
    for round in 0..4 {
        let word = format!("harbour{round}");
        // Behind its back, so that it has to find them by itself.
        let many = "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
                    SELECT l.workspace_id, uuidv7(), l.space_id,
                           'b' || $1 || lpad(to_hex(n), 5, '0') || 'z', l.id, $2 || ' ' || n
                      FROM access_lists l, generate_series(1, 1500) AS n WHERE l.id = $3::uuid";
        stage
            .db
            .run(many, &[&round.to_string(), &word, &list])
            .await?;
        stage.server.kill().await?;
        stage.server = stage.server.settings().clone().start().await?;
        // In the middle of it: some can be found by now, and most cannot.
        let who = stage.member(&owner)?;
        until("it has begun", async || {
            Ok(search(&who, "plan").await.is_ok())
        })
        .await?;
        stage.server.kill().await?;
        stage.server = stage.server.settings().clone().start().await?;
        until_whole(&stage).await?;
        let who = stage.member(&owner)?;
        // Each of these is in another part of what is read at once.
        for number in [1, 400, 700, 1100, 1500] {
            let title = format!("{word} {number}");
            let found = search(&who, &title).await?;
            assert_eq!(
                found.items.first().map(|hit| hit.title.as_str()),
                Some(title.as_str())
            );
            assert_eq!(found.index, IndexState::Ready);
        }
    }
    stage.end().await
}

/// The folder is a cache: whoever deletes it loses nothing.
#[tokio::test]
async fn a_cache_that_is_deleted_is_made_again() -> Result<()> {
    let mut stage = Stage::new().await?;
    until_whole(&stage).await?;
    let cache = stage.server.settings().cache();
    let index = cache.join("search").join(stage.world.a.id.0.to_string());
    ensure!(index.join("meta.json").exists(), "it is somewhere else");
    let settings = stage.server.settings().clone();
    stage.server.terminate()?;
    ensure!(stage.server.ends().await?.success(), "it did not stop");
    std::fs::remove_dir_all(&cache)?;
    stage.server = settings.start().await?;
    until_whole(&stage).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    assert_eq!(finds(&owner, "budget").await?, [stage.pages.child]);
    ensure!(index.join("meta.json").exists(), "it was not made again");

    // And while the server runs.
    std::fs::remove_dir_all(&cache)?;
    until("it finds a page", async || {
        Ok(finds(&owner, "budget")
            .await
            .is_ok_and(|found| found == [stage.pages.child]))
    })
    .await?;
    let edit = json!({ "title": "Harbour" });
    let rename = owner.call("change_page", &[&stage.pages.child]).body(&edit);
    rename.get::<serde_json::Value>().await?;
    until_found(&owner, "harbour", stage.pages.child).await?;
    stage.end().await
}

/// Whoever has search read pages again waits here, once it has begun and before it is stored.
const HOLD: [&str; 2] = [
    "CREATE FUNCTION hold_search_again() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
       PERFORM wait_at_door(); RETURN OLD; END $$",
    "CREATE TRIGGER hold_search_again BEFORE DELETE ON search_again FOR EACH ROW EXECUTE FUNCTION hold_search_again()",
];

/// Kills the server while it is about to have search read something again, and starts the next one.
async fn kill_before_it_is_read_again(stage: &mut Stage) -> Result<()> {
    stage.db.until_at_door(1).await?;
    stage.server.kill().await?;
    stage.db.open_door().await?;
    stage.server = stage.server.settings().clone().start().await?;
    Ok(())
}

/// A comment on words is there once its mark is stored, by a transaction that knows nothing of search. And a tag that has
/// another name is on more pages than anybody waits for. Both are stored with what is still to be done: a server that
/// is killed right after its answer leaves that to the next one, which has the same index.
#[tokio::test]
async fn what_search_has_to_read_again_outlives_the_server() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let new = json!({ "space_id": stage.pages.team.id, "title": "Ferry", "markdown": "It leaves at noon." });
    let page: Page = owner.call("create_page", &[]).body(&new).get().await?;
    let page = page.id;
    let new = json!({ "name": "Warranty", "color": "blue" });
    let tag: Tag = owner.call("create_tag", &[]).body(&new).get().await?;
    owner
        .call("tag_page", &[&page, &tag.id])
        .get::<serde_json::Value>()
        .await?;
    until_found(&owner, "warranty", page).await?;
    stage.db.shut_door().await?;
    for sql in HOLD {
        stage.db.run(sql, &[]).await?;
    }

    let all = json!({ "start": WORDS.0, "end": WORDS.1, "markdown": "Is the swordfish on board?" });
    let thread = owner.call("create_thread", &[&page]).body(&all);
    thread.get::<serde_json::Value>().await?;
    kill_before_it_is_read_again(&mut stage).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    until_found(&owner, "swordfish", page).await?;

    stage.db.shut_door().await?;
    let edit = json!({ "name": "Guarantee" });
    let rename = owner.call("change_tag", &[&tag.id]).body(&edit);
    rename.get::<serde_json::Value>().await?;
    kill_before_it_is_read_again(&mut stage).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    until_found(&owner, "guarantee", page).await?;
    assert_eq!(finds(&owner, "warranty").await?, []);
    stage.end().await
}
