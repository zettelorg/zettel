//! What an answer may do in a browser is said once, whatever answers.
//!
//! Several places know a policy: the layer around everything for the pages of the UI, the page in which a
//! block shows its HTML, a file, the documentation, the endpoint for AI clients. Of two policies a browser
//! lets pass only what both allow, and of two parts with one name it keeps the first: either way something
//! would stop working, or would be open, and nothing would say so. So every kind of answer has exactly one
//! policy, and no part of it twice.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use zettel_api::StoredFile;
use zettel_server::{Config, Embeds};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::sandbox::policy;
use crate::support::App;

#[tokio::test]
async fn no_answer_has_two_policies_or_one_part_of_it_twice() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let member = &world.a.member;
    let files = format!(
        "/api/workspaces/{}/pages/{}/files",
        world.a.id.0, pages.root.0
    );
    for embeds in [Embeds::On, Embeds::Off] {
        let config = Config {
            embeds,
            ..Config::for_tests()
        };
        let app = App::with_config(&db, config);
        let name = format!("?name={embeds:?}.png");
        let upload = app.call(Method::POST, &format!("{files}{name}"));
        let upload = upload.cookie(member).bytes(b"\x89PNG\r\n\x1a\n0123456789");
        let uploaded = upload.send().await?;
        ensure!(uploaded.status == StatusCode::CREATED, "{uploaded:?}");
        let file: StoredFile = uploaded.json()?;
        let file = format!("{files}/{}", file.id.0);
        let secret = "ab".repeat(32);
        // Whether somebody is signed in, and whether it is there at all, decides nothing about this.
        let asked = [
            // The pages of the UI, and what is no file of it.
            (Method::GET, "/".to_owned(), None),
            (Method::GET, "/w/family".to_owned(), None),
            (Method::GET, format!("/shared/{secret}"), None),
            (Method::GET, "/assets/nothing.js".to_owned(), None),
            (Method::GET, "/.well-known/nothing".to_owned(), None),
            // The page of a block, and what is beside it.
            (Method::GET, "/sandbox/still".to_owned(), None),
            (Method::GET, "/sandbox/other".to_owned(), None),
            // The API: an answer, a refusal, no route, a wrong method.
            (Method::GET, "/api/health".to_owned(), None),
            (Method::GET, "/api/session".to_owned(), None),
            (Method::GET, "/api/session".to_owned(), Some(member)),
            (Method::GET, "/api/nothing".to_owned(), None),
            (Method::DELETE, "/api/health".to_owned(), None),
            (Method::GET, format!("/api/shared/{secret}"), None),
            // What has a policy of its own.
            (Method::GET, file.clone(), Some(member)),
            (
                Method::GET,
                format!("{file}?disposition=inline"),
                Some(member),
            ),
            (Method::GET, file, None),
            (Method::GET, "/api/docs/".to_owned(), None),
            (Method::GET, "/api/openapi.json".to_owned(), None),
            (Method::POST, "/api/mcp".to_owned(), None),
            (Method::GET, "/api/mcp".to_owned(), None),
        ];
        let mut of_the_ui = Vec::new();
        for (method, uri, who) in asked {
            let call = app.call(method.clone(), &uri);
            let call = match who {
                Some(who) => call.cookie(who),
                None => call,
            };
            let answer = call.undescribed().await?;
            let parts = policy(&answer).with_context(|| format!("{method} {uri}"))?;
            ensure!(!parts.is_empty(), "{method} {uri} says nothing");
            if uri == "/" || uri.starts_with("/assets/") {
                of_the_ui.push(parts);
            }
        }
        // A worker of the UI has no policy but the one that its own file comes with, so what is under
        // `/assets` says what a page says. The browser tests ask for the real files of the workers.
        let [page, file] = of_the_ui.as_slice() else {
            anyhow::bail!("{} answers of the UI", of_the_ui.len());
        };
        ensure!(
            page == file,
            "a file of the UI says {file:?}, a page {page:?}"
        );
    }
    db.close().await
}
