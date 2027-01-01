//! What an admin sees of the index, and does with it.

use std::collections::BTreeMap;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::Value;
use zettel_api::{
    ApiErrorCode, IndexProgress, IndexState, SearchCoverage, SearchIndexInfo, SearchResponse,
};
use zettel_doc::blocks::SearchText;
use zettel_test_support::fixtures::{Comments, paragraph, words};
use zettel_text::SEARCHED_TEXT;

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
    // How many pages there are would tell of private ones.
    let shown = library.act(admin, Method::GET, STATE, Value::Null).await?;
    let shown = shown.json::<BTreeMap<String, Value>>()?;
    let names: Vec<_> = shown.keys().map(String::as_str).collect();
    assert_eq!(names, ["size_kib", "state", "written_at"]);
    assert_eq!(before.state, IndexProgress::Ready);
    assert!(before.written_at.is_some());

    let at = uri(&library.world.a, REBUILD);
    let asked = send(&library.app, admin, Method::POST, &at, Value::Null).await?;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    loop {
        // It answers all the time, and nobody is told that something is missing.
        let answer = library.search(library.member(), &query("plan")).await?;
        assert_eq!(titles(&answer), ["Plan"]);
        assert_eq!(answer.index, IndexState::Ready);
        if state().await?.state == IndexProgress::Ready {
            break;
        }
    }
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

/// A page with a little less text than is searched, with just as much, and with more, and a short one about which people
/// say more than that. It says that some of it cannot be found, wherever it was cut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_that_is_too_long_says_so() -> Result<()> {
    let library = Library::new().await?;
    let line = "nothing here ".repeat(80);
    let line = line.trim();
    let bodies = zettel_test_support::fixtures::Bodies::new(&library.db, &library.world.a);
    bodies.await?;
    for (title, length) in [
        ("Shorter", SEARCHED_TEXT - 1),
        ("Even", SEARCHED_TEXT),
        ("Longer", SEARCHED_TEXT + 1),
        ("Endless", 2 * SEARCHED_TEXT),
    ] {
        let mut blocks = vec![paragraph("beginning")];
        let left = length - "beginning".len();
        blocks.extend(std::iter::repeat_n(paragraph(line), left / line.len()));
        blocks.push(paragraph(&"x".repeat(left % line.len())));
        let text = SearchText::of(&blocks);
        let page = library
            .page(library.pages.team.top(), title, &["later"])
            .await?;
        let store = "UPDATE page_projection SET search_text = $2 WHERE page_id = $1::uuid";
        library
            .db
            .run(store, &[&page.0.to_string(), text.to_stored()])
            .await?;
    }
    let top = library.pages.team.top();
    let discussed = library.page(top, "Discussed", &["beginning"]).await?;
    let owner = &library.world.a.owner;
    let comments = Comments::new(&library.db, &library.world.a);
    let (thread, _) = comments.thread(discussed, owner, &words("first")).await?;
    let fill = "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                SELECT $1::uuid, uuidv7(), $2::uuid, $3::uuid, $4::uuid,
                       jsonb_build_array(jsonb_build_object(
                         'type', 'text', 'text', rpad('more ', 2000, 'more '), 'marks', '[]'::jsonb))
                  FROM generate_series(1, 5000)";
    let ids = [library.world.a.id.0, discussed.0, thread.0, owner.id.0].map(|id| id.to_string());
    library
        .db
        .run(fill, &ids.each_ref().map(String::as_str))
        .await?;
    // They are too much to be read in one go.
    let is_whole = |answer: &SearchResponse| answer.index == IndexState::Ready;
    let answer = library
        .until(library.member(), &query("beginning"), is_whole)
        .await?;
    let mut found: Vec<_> = answer
        .items
        .iter()
        .map(|hit| (hit.title.as_str(), hit.coverage))
        .collect();
    found.sort_by_key(|(title, _)| *title);
    let (whole, in_part) = (SearchCoverage::Whole, SearchCoverage::InPart);
    let expected = [
        ("Discussed", in_part),
        ("Endless", in_part),
        ("Even", whole),
        ("Longer", in_part),
        ("Shorter", whole),
    ];
    assert_eq!(found, expected);
    library.close().await
}
