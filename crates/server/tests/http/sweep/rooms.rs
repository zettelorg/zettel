//! The server for a case that changes what is on a page.

use std::time::Duration;

use anyhow::Result;
use zettel_test_support::TestDb;

use crate::support::App;

/// All others are tried on a server without the right to write the text of pages, which does nothing by
/// itself.
const CHANGE_TEXT: [&str; 5] = [
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore",
];

pub(super) async fn app_for(op: &str, db: &TestDb) -> Result<App> {
    if !CHANGE_TEXT.contains(&op) {
        return Ok(App::new(db));
    }
    // It would go back on its page after ten seconds, while the rows are compared.
    db.run("DELETE FROM page_doc_unseen", &[]).await?;
    let app = App::with_rooms(db).await?;
    // Nor may the rest that a server finds undone when it starts.
    while !(app.state()?.db().bodies_behind(None, 1).await?).is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Ok(app)
}
