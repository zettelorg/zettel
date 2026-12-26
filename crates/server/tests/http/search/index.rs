//! What an admin sees of the index, and does with it.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::Value;
use zettel_api::{ApiErrorCode, IndexState, SearchIndexInfo};

use super::{Library, query, titles};
use crate::tenancy::{send, uri};

const STATE: &str = "/search/state";
const REBUILD: &str = "/search/rebuild";

#[tokio::test]
async fn an_admin_sees_the_index_and_has_it_made_anew_while_everybody_searches() -> Result<()> {
    let library = Library::new().await?;
    let admin = &library.world.a.admin;
    let state = async || {
        let state = library.act(admin, Method::GET, STATE, Value::Null).await?;
        state.json::<SearchIndexInfo>()
    };
    let before = state().await?;
    // The trash is not in it.
    assert_eq!((before.pages, before.pages_in_part), (7, 0));
    assert_eq!(before.state, IndexState::Ready);
    assert!(before.written_at.is_some());

    let at = uri(&library.world.a, REBUILD);
    let asked = send(&library.app, admin, Method::POST, &at, Value::Null).await?;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    loop {
        // It answers all the time, and nobody is told that something is missing.
        let answer = library.search(library.member(), &query("plan")).await?;
        assert_eq!(titles(&answer), ["Plan"]);
        assert_eq!(answer.index, IndexState::Ready);
        if state().await?.state == IndexState::Ready {
            break;
        }
    }
    assert_eq!(state().await?.pages, 7);
    let refused = send(
        &library.app,
        library.member(),
        Method::POST,
        &at,
        Value::Null,
    )
    .await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    library.close().await
}
