//! The server for a case that changes what is on a page.

use std::net::{IpAddr, SocketAddr};

use anyhow::Result;
use zettel_db::Db;
use zettel_fetch_mock::{Internet, Reply};
use zettel_server::{AppState, Cpu, Meaning};
use zettel_test_support::{Seen, TestDb, until, until_seen};

use crate::support::{App, config, fetcher_in};

/// All others are tried on a server without the right to write the text of pages, which does nothing by
/// itself.
const CHANGE_TEXT: [&str; 6] = [
    "POST /api/workspaces/{workspace_id}/pages",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore",
];

/// This one asks another server, so it gets an internet with one that has what it asks for.
const FETCHES: &str = "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/fetch";

/// Needs a server that has search by meaning.
const TRIES_A_MODEL: &str = "POST /api/admin/meaning/trial";

/// Where that is.
pub(super) const A_FILE: &str = "http://example.org/notes.txt";

fn internet() -> Internet {
    let (internet, site) = (Internet::new(), IpAddr::from([93, 184, 216, 34]));
    internet.name("example.org", &[&[site]]);
    let reply = |_: &str| Reply::ok("text/plain", "The bytes of a file");
    internet.site(SocketAddr::new(site, 80), reply);
    internet
}

pub(super) async fn app_for(op: &str, db: &TestDb) -> Result<App> {
    if op == FETCHES {
        let state = AppState::new(Db::from_pool(db.pool().clone()), config());
        return Ok(App::with_state(state.with_fetcher(fetcher_in(&internet()))));
    }
    if op == TRIES_A_MODEL {
        let (db, config) = (Db::from_pool(db.pool().clone()), config());
        let meaning = Meaning::without_a_model(db.clone(), Cpu::default(), &config);
        let state = AppState::new(db, config);
        return Ok(App::with_state(state.with_meaning(meaning)));
    }
    if !CHANGE_TEXT.contains(&op) {
        return Ok(App::new(db));
    }
    // It would go back on its page after ten seconds, while the rows are compared.
    db.run("DELETE FROM page_doc_unseen", &[]).await?;
    let app = App::with_rooms(db).await?;
    // Nor may the rest that a server finds undone when it starts.
    until_settled(&app, db).await?;
    Ok(app)
}

/// The pages whose log goes on after their snapshot. Such a snapshot is the last thing that is stored when a page is
/// settled: after its blocks, which is all that `bodies_behind` looks at, and after the version of it.
const WITHOUT_THEIR_SNAPSHOT: &str = "SELECT DISTINCT d.page_id::text FROM page_doc d
      JOIN page_doc_update u ON u.workspace_id = d.workspace_id AND u.page_id = d.page_id
       AND u.generation = d.generation AND u.seq > d.snapshot_seq
     WHERE d.damage IS NULL";

/// Waits until everything is stored that follows from what is on the pages by now. A page that nobody has open gets it
/// right after a change, but after the answer. Only a server with rooms does any of it.
///
/// Whoever compares rows takes the first ones after this: what is settled later would look like a change, for good.
pub(super) async fn until_settled(app: &App, db: &TestDb) -> Result<()> {
    // What is asked of the assistant goes on after its answer. No table says that of all of it: help with a text that waits
    // for its go-ahead has left nothing anywhere, and takes its part of the day later.
    until("the assistant has done what it was asked for", async || {
        Ok(!app.is_assistant_at_work())
    })
    .await?;
    let Ok(state) = app.state() else {
        return Ok(());
    };
    until("the server has settled all pages", async || {
        Ok(state.db().bodies_behind(None, 1).await?.is_empty())
    })
    .await?;
    until_seen("every page has its snapshot", async || {
        let without = db.texts(WITHOUT_THEIR_SNAPSHOT, &[]).await?;
        Ok(if without.is_empty() {
            Seen::Yes(())
        } else {
            Seen::NotYet(format!("not {without:?}"))
        })
    })
    .await
}
