//! The server for a case that changes what is on a page.

use std::net::{IpAddr, SocketAddr};

use anyhow::Result;
use zettel_db::Db;
use zettel_fetch_mock::{Internet, Reply};
use zettel_server::AppState;
use zettel_test_support::{TestDb, until};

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
    if !CHANGE_TEXT.contains(&op) {
        return Ok(App::new(db));
    }
    // It would go back on its page after ten seconds, while the rows are compared.
    db.run("DELETE FROM page_doc_unseen", &[]).await?;
    let app = App::with_rooms(db).await?;
    // Nor may the rest that a server finds undone when it starts.
    until_settled(op, &app).await?;
    Ok(app)
}

/// Waits until everything is stored that follows from what is on the pages by now. A page that nobody has open gets it
/// right after a change, but after the answer. Only a server for `op` that writes text does any of it.
pub(super) async fn until_settled(op: &str, app: &App) -> Result<()> {
    if !CHANGE_TEXT.contains(&op) {
        return Ok(());
    }
    until("the server has settled all pages", async || {
        Ok(app.state()?.db().bodies_behind(None, 1).await?.is_empty())
    })
    .await
}
