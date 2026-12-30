//! The form of the standard: what a provider sends that is no authentik, or is wrong.

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::{Value, json};

use super::Listed;

fn body(answer: &crate::support::Answer) -> Result<Value> {
    serde_json::from_slice(&answer.body).with_context(|| format!("no JSON: {answer:?}"))
}

fn ana() -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"], "externalId": "s1", "userName": "Ana",
        "displayName": "Ana Baker", "emails": [{ "value": "ana.b@example.org" }], "title": "Cook",
        "nickName": "Annie",
    })
}

/// It reads what it wrote, and nothing that Zettel knows of her besides, or of anybody else.
#[tokio::test]
async fn the_provider_reads_what_it_has_written_and_no_more() -> Result<()> {
    let it = Listed::new().await?;
    let answer = it.ask(Method::POST, "/Users", Some(ana())).await?;
    assert_eq!(answer.status.as_u16(), 201);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/scim+json"
    );
    let made = body(&answer)?;
    let id = made["id"].as_str().context("no id")?.to_owned();
    assert_eq!(
        answer.headers[header::LOCATION].to_str()?,
        made["meta"]["location"]
    );
    let expected = json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"], "id": id, "externalId": "s1", "userName": "Ana",
        "displayName": "Ana Baker", "name": { "formatted": "Ana Baker" }, "active": true,
        "emails": [{ "value": "ana.b@example.org", "primary": true }], "meta": made["meta"],
    });
    assert_eq!(made, expected);
    // She has chosen another name here, and an admin has made her one.
    let change = "UPDATE users SET display_name = 'Queen Ana', instance_role = 'admin' WHERE display_name = 'Ana Baker'";
    it.rig.db.run(change, &[]).await?;
    let all = body(&it.ask(Method::GET, "/Users", None).await?)?;
    assert_eq!(all["totalResults"], 1, "Root and Ana are on no list");
    assert_eq!(all["Resources"], json!([expected]));
    let one = body(&it.ask(Method::GET, &format!("/Users/{id}"), None).await?)?;
    assert_eq!(one, expected);
    it.close().await
}

#[tokio::test]
async fn one_is_found_by_name_and_a_list_comes_in_pieces() -> Result<()> {
    let it = Listed::new().await?;
    for n in 0..5 {
        let sent = json!({ "externalId": format!("s{n}"), "userName": format!("p{n}") });
        it.ask(Method::POST, "/Users", Some(sent)).await?;
        let sent = json!({ "externalId": format!("g{n}"), "displayName": format!("group {n}") });
        it.ask(Method::POST, "/Groups", Some(sent)).await?;
    }
    let ask = async |path: &str| body(&it.ask(Method::GET, path, None).await?);
    let found = ask("/Users?filter=userName%20eq%20%22P3%22").await?;
    assert_eq!(
        (&found["totalResults"], &found["Resources"][0]["externalId"]),
        (&json!(1), &json!("s3"))
    );
    let found = ask("/Users?filter=externalId+eq+%22s9%22").await?;
    assert_eq!(
        (&found["totalResults"], &found["Resources"]),
        (&json!(0), &json!([]))
    );
    let found =
        ask("/Groups?filter=displayName+eq+%22group+4%22&excludedAttributes=members").await?;
    assert_eq!(found["Resources"][0]["externalId"], "g4");
    let piece = ask("/Users?startIndex=4&count=3").await?;
    let size = (
        &piece["totalResults"],
        &piece["startIndex"],
        &piece["itemsPerPage"],
    );
    assert_eq!(size, (&json!(5), &json!(4), &json!(2)));
    let none = ask("/Groups?startIndex=0&count=0").await?;
    assert_eq!(
        (&none["totalResults"], &none["itemsPerPage"]),
        (&json!(5), &json!(0))
    );
    for path in [
        "/Users?filter=userName+sw+%22p%22",
        "/Groups?filter=members+eq+%22x%22",
        "/Users?filter=userName+eq+%22a%5Cu0000%22",
    ] {
        let answer = it.ask(Method::GET, path, None).await?;
        assert_eq!(
            (answer.status.as_u16(), &body(&answer)?["scimType"]),
            (400, &json!("invalidFilter"))
        );
    }
    it.close().await
}

/// Two ways in which other providers say that somebody is gone. What else is in the request may be something that nobody can
/// read, also when all of the person is sent.
#[tokio::test]
async fn somebody_is_changed_in_parts() -> Result<()> {
    let it = Listed::new().await?;
    let made = body(&it.ask(Method::POST, "/Users", Some(ana())).await?)?;
    let path = format!("/Users/{}", made["id"].as_str().context("no id")?);
    let suspended = "SELECT id::text FROM users WHERE disabled_by_provider";
    for value in [json!({ "active": false }), json!({ "active": "True" })] {
        let sent = json!({ "Operations": [{ "op": "Replace", "value": value }] });
        let answer = it.ask(Method::PATCH, &path, Some(sent)).await?;
        let is_active = value["active"] != json!(false);
        assert_eq!(body(&answer)?["active"], is_active);
        assert_eq!(it.rig.count(suspended).await?, usize::from(!is_active));
    }
    // What is left out stays: her address, and that she is active.
    let sent = json!({ "externalId": "s1", "userName": "ana.b" });
    let now = body(&it.ask(Method::PUT, &path, Some(sent)).await?)?;
    assert_eq!(
        (&now["userName"], &now["active"]),
        (&json!("ana.b"), &json!(true))
    );
    assert_eq!(now["emails"], made["emails"]);
    assert_eq!(
        now["displayName"], "Ana Baker",
        "what she signs in with is no new name"
    );
    let named = "SELECT id::text FROM users WHERE display_name = 'Ana Baker'";
    assert_eq!(it.rig.count(named).await?, 1);
    let odd = json!({ "op": "add", "path": "urn:example:2.0:User:cost_center", "value": 1 });
    let gone = json!({ "op": "replace", "path": "active", "value": false });
    let odd = json!({ "Operations": [odd, gone] });
    let whole = json!({ "externalId": "a b", "userName": "a\u{0}", "emails": 1, "name": "x", "active": false });
    for (method, sent) in [(Method::PATCH, odd), (Method::PUT, whole)] {
        let answer = it.ask(method, &path, Some(sent)).await?;
        assert_eq!(answer.status.as_u16(), 200, "{answer:?}");
        assert_eq!(it.rig.count(suspended).await?, 1);
        let back = json!({ "externalId": "s1", "active": true });
        it.ask(Method::PUT, &path, Some(back)).await?;
        assert_eq!(it.rig.count(suspended).await?, 0);
    }
    // She is who she is.
    let sent = json!({ "externalId": "s2", "userName": "ana.b" });
    let answer = it.ask(Method::PUT, &path, Some(sent)).await?;
    assert_eq!(
        (answer.status.as_u16(), &body(&answer)?["scimType"]),
        (409, &json!("mutability"))
    );
    it.close().await
}

#[tokio::test]
async fn what_is_wrong_is_refused_and_changes_nothing() -> Result<()> {
    let it = Listed::new().await?;
    let nobody = "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002";
    let patch = |operation: Value| Some(json!({ "Operations": [operation] }));
    let long = json!({ "externalId": "s1", "userName": "x".repeat(1024 * 1024) });
    for (method, path, sent, status) in [
        (Method::GET, nobody, None, 404),
        (Method::DELETE, nobody, None, 404),
        (Method::PUT, nobody, Some(ana()), 404),
        (Method::GET, "/Users/none", None, 404),
        (Method::DELETE, "/Groups/none", None, 404),
        (Method::POST, "/Users", Some(json!([])), 400),
        (
            Method::POST,
            "/Users",
            Some(json!({ "userName": "ana" })),
            400,
        ),
        (
            Method::POST,
            "/Users",
            Some(json!({ "externalId": "a b" })),
            400,
        ),
        (Method::POST, "/Users", Some(long), 413),
        (
            Method::POST,
            "/Groups",
            Some(json!({ "externalId": "g1" })),
            400,
        ),
        (Method::PATCH, nobody, patch(json!({ "op": "move" })), 400),
        (
            Method::PATCH,
            nobody,
            patch(json!({ "op": "replace", "path": "active", "value": 7 })),
            400,
        ),
        (
            Method::PATCH,
            nobody,
            patch(json!({ "op": "replace", "path": "active", "value": true })),
            404,
        ),
    ] {
        let answer = it.ask(method.clone(), path, sent).await?;
        assert_eq!(
            answer.status.as_u16(),
            status,
            "{method} {path}: {answer:?}"
        );
        let error = body(&answer)?;
        assert_eq!(error["status"], status.to_string(), "{method} {path}");
        assert!(error["detail"].is_string());
    }
    let answer = it.ask(Method::PUT, "/Users", Some(ana())).await?;
    assert_eq!(answer.status.as_u16(), 405);
    let answer = it.ask(Method::GET, "/Bulk", None).await?;
    assert_eq!(answer.status.as_u16(), 404);
    let rows = "SELECT id::text FROM scim_people UNION SELECT id::text FROM scim_groups";
    assert_eq!(it.rig.count(rows).await?, 0);
    it.close().await
}

/// A list of members can be sent whole. One that is not there is no empty one.
#[tokio::test]
async fn a_group_is_sent_whole_or_in_parts() -> Result<()> {
    let it = Listed::new().await?;
    let made = body(&it.ask(Method::POST, "/Users", Some(ana())).await?)?;
    let id = made["id"].clone();
    let sent = json!({ "displayName": "cooks", "members": [{ "value": id }, { "value": "none" }] });
    let answer = it.ask(Method::POST, "/Groups", Some(sent)).await?;
    let group = body(&answer)?;
    assert_eq!(group["members"], json!([{ "value": id, "type": "User" }]));
    let path = format!("/Groups/{}", group["id"].as_str().context("no id")?);
    let sent = json!({ "displayName": "bakers" });
    let now = body(&it.ask(Method::PUT, &path, Some(sent)).await?)?;
    assert_eq!(
        (&now["displayName"], &now["members"]),
        (&json!("bakers"), &group["members"])
    );
    let sent = json!({ "displayName": "bakers", "members": [] });
    let now = body(&it.ask(Method::PUT, &path, Some(sent)).await?)?;
    assert_eq!(now["members"], json!([]));
    let answer = it.ask(Method::DELETE, &path, None).await?;
    assert_eq!((answer.status.as_u16(), answer.body.len()), (204, 0));
    it.close().await
}

/// Two groups are never one, whatever is sent.
#[tokio::test]
async fn an_id_of_the_provider_is_for_one_group() -> Result<()> {
    let it = Listed::new().await?;
    let mut ids = Vec::new();
    for name in ["cooks", "bakers", "cooks"] {
        let sent = json!({ "externalId": format!("id of {name}"), "displayName": name });
        let made = body(&it.ask(Method::POST, "/Groups", Some(sent)).await?)?;
        ids.push(made["id"].as_str().context("no id")?.to_owned());
    }
    assert_eq!(ids[0], ids[2]);
    let path = format!("/Groups/{}", ids[1]);
    for (id, status) in [("id of cooks".to_owned(), 409), ("x".repeat(256), 400)] {
        let sent = json!({ "Operations": [{ "op": "replace", "value": { "externalId": id } }] });
        let answer = it.ask(Method::PATCH, &path, Some(sent)).await?;
        assert_eq!(answer.status.as_u16(), status, "{answer:?}");
    }
    it.close().await
}

/// What a provider asks for before it sends anything.
#[tokio::test]
async fn the_server_says_what_it_can_do() -> Result<()> {
    let it = Listed::new().await?;
    let ask = async |path: &str| body(&it.ask(Method::GET, path, None).await?);
    let config = ask("/ServiceProviderConfig").await?;
    let can = |what: &str| config[what]["supported"].clone();
    assert_eq!(
        (can("patch"), can("filter"), can("bulk")),
        (json!(true), json!(true), json!(false))
    );
    let kinds = ask("/ResourceTypes").await?;
    assert_eq!(
        (&kinds["totalResults"], &kinds["Resources"][0]["endpoint"]),
        (&json!(2), &json!("/Users"))
    );
    let schemas = ask("/Schemas").await?;
    let first = &schemas["Resources"][0];
    assert_eq!(first["id"], "urn:ietf:params:scim:schemas:core:2.0:User");
    let names = first["attributes"].as_array().context("no attributes")?;
    let names: Vec<_> = names.iter().filter_map(|it| it["name"].as_str()).collect();
    // All that a person can have here: see `the_provider_reads_what_it_has_written_and_no_more`.
    let kept = [
        "externalId",
        "userName",
        "displayName",
        "name",
        "active",
        "emails",
    ];
    assert_eq!(names, kept);
    it.close().await
}
