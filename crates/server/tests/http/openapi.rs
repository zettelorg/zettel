//! The OpenAPI document and the page that shows it.

use anyhow::{Context as _, Result};
use axum::http::{StatusCode, header};
use zettel_api::ApiErrorCode;
use zettel_server::ApiError;
use zettel_test_support::TestDb;

use crate::support::App;

#[tokio::test]
async fn the_document_is_served_and_matches_codegen() -> Result<()> {
    let db = TestDb::new().await?;
    let mut served: serde_json::Value = App::new(&db).get("/api/openapi.json").await?.json()?;
    let mut generated: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    // What the page adds for whoever reads it (`src/docs.rs`), and leaves out.
    for (path, item) in served["paths"].as_object_mut().context("no paths")? {
        for (method, operation) in item.as_object_mut().context("no routes")? {
            let help = operation
                .as_object_mut()
                .and_then(|it| it.remove("security"));
            assert!(
                help.is_some(),
                "{method} {path} says nobody who may call it"
            );
            let json = operation.pointer_mut("/requestBody/content/application~1json");
            json.and_then(|json| json.as_object_mut()?.remove("example"));
        }
    }
    for item in generated["paths"]
        .as_object_mut()
        .context("no paths")?
        .values_mut()
    {
        let routes = item.as_object_mut().context("no routes")?;
        routes.retain(|_, operation| operation["x-not-built"] != true);
    }
    let paths = generated["paths"].as_object_mut().context("no paths")?;
    paths.retain(|_, item| item.as_object().is_some_and(|routes| !routes.is_empty()));
    assert_eq!(served["paths"], generated["paths"]);
    let schemas = "/components/schemas";
    assert_eq!(served.pointer(schemas), generated.pointer(schemas));
    for path in ["/api/health", "/api/info", "/api/session"] {
        assert!(served["paths"][path]["get"].is_object(), "{path}");
    }
    db.close().await
}

/// utoipa keeps the extensions of an operation in a map without an order, so written directly the
/// document would differ from run to run and `check:gen` would fail at random.
#[test]
fn the_document_is_the_same_every_time() -> Result<()> {
    let first = zettel_server::openapi_json()?;
    for _ in 0..20 {
        assert_eq!(zettel_server::openapi_json()?, first);
    }
    Ok(())
}

#[tokio::test]
async fn swagger_ui_is_served() -> Result<()> {
    let db = TestDb::new().await?;
    let page = App::new(&db).get("/api/docs/").await?;
    assert_eq!(page.status, StatusCode::OK);
    db.close().await
}

/// Swagger UI has an icon of its own at these addresses. The tab of this page shows Zettel's.
#[tokio::test]
async fn the_documentation_has_the_icon_of_the_app() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let icons: [(&str, &[u8]); 2] = [
        (
            "/api/docs/favicon-16x16.png",
            include_bytes!("../../src/docs/favicon-16x16.png"),
        ),
        (
            "/api/docs/favicon-32x32.png",
            include_bytes!("../../src/docs/favicon-32x32.png"),
        ),
    ];
    let page = app.get("/api/docs/").await?;
    let page = String::from_utf8_lossy(&page.body).into_owned();
    for (address, file) in icons {
        let name = address.trim_start_matches("/api/docs/");
        assert!(
            page.contains(&format!("href=\"./{name}\"")),
            "{name}: {page}"
        );
        let icon = app.get(address).await?;
        assert_eq!(icon.status, StatusCode::OK, "{address}");
        assert_eq!(icon.headers[header::CONTENT_TYPE], "image/png", "{address}");
        assert_eq!(&icon.body[..], file, "{address}");
    }
    db.close().await
}

#[test]
fn openapi_documents_the_error_body_and_response() -> Result<()> {
    let doc: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let components = &doc["components"];
    assert!(components["schemas"]["ApiErrorBody"].is_object());
    let codes = &components["schemas"]["ApiErrorCode"];
    for code in ApiErrorCode::ALL {
        let status = ApiError::new(*code, "x").status().as_u16();
        assert_eq!(codes["x-status"][code.as_str()], status, "{codes}");
    }
    assert_eq!(
        components["responses"]["ApiError"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/ApiErrorBody"
    );
    Ok(())
}

/// `(status = 4xx, response = ApiError)` on every route, so clients can rely
/// on one error shape and no route repeats it.
#[test]
fn every_documented_failure_is_the_shared_error_response() -> Result<()> {
    let doc: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let operations = doc["paths"]
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(path, item)| {
            item.as_object()
                .into_iter()
                .flatten()
                .map(move |op| (path, op))
        });
    let mut failures = 0;
    for (path, (method, operation)) in operations {
        for (status, response) in operation["responses"].as_object().into_iter().flatten() {
            // 303 is how a browser gets back from the sign-in provider, whatever happened, 101 how a
            // WebSocket begins, and 304 and 416 are about the bytes of a file and have no body.
            if status.starts_with('2') || matches!(status.as_str(), "101" | "303" | "304" | "416") {
                continue;
            }
            failures += 1;
            assert_eq!(
                response["$ref"], "#/components/responses/ApiError",
                "{method} {path} {status}"
            );
        }
    }
    assert!(failures > 0, "no documented failure was checked");
    Ok(())
}

/// What a list says as `next` is what it takes as `after`: nobody has to know that it is the id of a page.
#[test]
fn the_tree_says_how_to_go_on() -> Result<()> {
    let doc: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let next = &doc["components"]["schemas"]["TreePage"]["properties"]["next"];
    assert!(next.to_string().contains("send it as `after`"), "{next}");
    let after = &doc["paths"]["/api/workspaces/{workspace_id}/tree"]["get"]["parameters"];
    assert!(
        after
            .to_string()
            .contains("The `next` of the answer before"),
        "{after}"
    );
    Ok(())
}
