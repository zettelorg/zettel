//! Finding a page by what is on it, from the letter that somebody types to the row that somebody else sees.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    IndexState, PageId, SearchIndexInfo, SearchRequest, SearchResponse, SearchSort, TokenScope,
    Typing,
};
use zettel_e2e::{Assistant, Member, Speaks, Stage, Told, typed, until};
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient};

use crate::command_line::{json as answer_of, sign_in};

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
        filters: Vec::new(),
        sort: SearchSort::Best,
        after: None,
    };
    Ok(who.call("search_pages", &[]).body(&request).get().await?)
}

async fn finds(who: &Member, text: &str) -> Result<Vec<PageId>> {
    let found = search(who, text).await?;
    Ok(found.hits.iter().map(|hit| hit.page.id).collect())
}

/// Until `who` finds just this page with these words.
async fn until_found(who: &Member, text: &str, page: PageId) -> Result<()> {
    until(text, async || Ok(finds(who, text).await? == [page])).await
}

/// Everything that the database has can be found, and nothing else.
async fn until_whole(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let live = "SELECT count(*)::text FROM pages WHERE trashed_at IS NULL
                   AND workspace_id = (SELECT id FROM workspaces WHERE slug = 'a')";
    until("the index is whole", async || {
        let state = owner.call("get_search_state", &[]);
        let state: SearchIndexInfo = state.get().await?;
        let count = stage.db.texts(live, &[]).await?;
        let count = count.into_iter().flatten().next().context("no number")?;
        Ok(state.state == IndexState::Ready && state.pages.to_string() == count)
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
    let hit = answer.hits.first().context("nothing found")?;
    let url = format!("{}/w/a/p/{}", stage.server.url(), page.0.simple());
    assert_eq!(hit.url, url);

    let shell = sign_in(&stage.server, &a.owner.email, "a").await?;
    let at_shell: SearchResponse =
        answer_of(&shell, "pages search --text quince --no-after").await?;
    assert_eq!(at_shell.hits.first().map(|hit| hit.page.id), Some(page));
    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Read).await?;
    let assistant = Assistant::connect(&stage.server.url(), &secret, Speaks::Newest).await?;
    let asked = json!({ "text": "quince" });
    let Told::Done(told) = assistant.call("search_pages", asked).await? else {
        anyhow::bail!("the assistant was refused");
    };
    let told = &told["hits"][0];
    ensure!(
        told["page"]["title"] == "Plan" && told["url"] == url.as_str(),
        "{told}"
    );

    assert_eq!(finds(&guest, "quince").await?, []);
    let restrict = owner.call("restrict_page", &[&page]);
    restrict.body(&json!({ "keep": "only_me" })).done().await?;
    let after = search(&admin, "quince").await?;
    assert_eq!(
        (after.hits.len(), after.next, after.read_as.len()),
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
        let last = format!("{word} 1500");
        let found = search(&who, &last).await?;
        assert_eq!(
            found.hits.first().map(|hit| hit.page.title.as_str()),
            Some(last.as_str())
        );
        assert_eq!(found.index, IndexState::Ready);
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
    let edit = json!({ "edit": "set_title", "title": "Harbour" });
    let rename = owner.call("change_page", &[&stage.pages.child]).body(&edit);
    rename.get::<serde_json::Value>().await?;
    until_found(&owner, "harbour", stage.pages.child).await?;
    stage.end().await
}
