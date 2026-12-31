//! People in the values of pages, for the assistant: that there is somebody it has to know, and who it is nobody has agreed to
//! tell a provider.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, DatabaseWorld, PageWorld, World};

use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

struct Stage {
    db: TestDb,
    world: World,
    databases: DatabaseWorld,
    app: App,
}

impl Stage {
    /// The rest of the address of `tasks`, and a question for the member: by the member, or by their assistant.
    async fn asks(
        &self,
        assistant: bool,
        method: Method,
        rest: &str,
        body: Value,
    ) -> Result<Answer> {
        let app = if assistant {
            &self.app.as_the_assistant()
        } else {
            &self.app
        };
        let at = uri(
            &self.world.a,
            &format!("/databases/{}{rest}", self.databases.tasks.0),
        );
        let call = app.call(method, &at).cookie(&self.world.a.member);
        let call = if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        };
        call.undescribed().await
    }
}

#[tokio::test]
async fn somebody_in_a_value_is_you_or_someone_and_no_question_finds_out_who() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let databases = DatabaseWorld::create(&db, &world.a, &pages).await?;
    AssistantWorld::create(&db, &world.a)
        .await?
        .agree(&db, &world.a, &world.a.member)
        .await?;
    AssistantWorld::open(&db, pages.team.id).await?;
    let app = App::new(&db);
    let stage = Stage {
        db,
        world,
        databases,
        app,
    };
    let (a, db) = (&stage.world.a, &stage.db);
    let (member, admin) = (a.member.id.0.to_string(), a.admin.id.0.to_string());
    for (id, name) in [(&member, "PERSON-MEMBER"), (&admin, "PERSON-ADMIN")] {
        db.run(
            "UPDATE users SET display_name = $2 WHERE id = $1::uuid",
            &[id, name],
        )
        .await?;
    }
    // `seeds` has the member, and `beds` the admin.
    let beds = uri(a, &format!("/pages/{}/properties", stage.databases.beds.0));
    let changed = send(
        &stage.app,
        &a.member,
        Method::PATCH,
        &beds,
        json!({ "values": { "Who": admin } }),
    )
    .await?;
    ensure!(changed.status.is_success(), "{changed:?}");
    // A view that names both, in groups by who it is.
    let view = json!({
        "name": "Theirs", "layout": "board", "group_by": "Who",
        "filters": [{ "property": "Who", "is": "any_of", "value": [member, admin] }],
    });
    let made = stage.asks(false, Method::POST, "/views", view).await?;
    ensure!(made.status == 201, "{made:?}");
    let view = made.json::<Value>()?["id"].clone();

    let rows = json!({ "sorts": [{ "field": "title" }] });
    for (method, rest, body) in [
        (Method::GET, "", Value::Null),
        (Method::POST, "/search", rows.clone()),
        (Method::POST, "/search", json!({ "view_id": view })),
    ] {
        let own = stage
            .asks(false, method.clone(), rest, body.clone())
            .await?;
        let own = String::from_utf8_lossy(&own.body).into_owned();
        ensure!(own.contains(&admin), "the member is not told: {own}");
        let told = stage.asks(true, method, rest, body).await?;
        ensure!(told.status.is_success(), "{told:?}");
        let told = String::from_utf8_lossy(&told.body).into_owned();
        for named in [member.as_str(), &admin, "PERSON-"] {
            ensure!(!told.contains(named), "{rest} tells of {named}: {told}");
        }
    }
    let told: Value = stage
        .asks(true, Method::POST, "/search", rows)
        .await?
        .json()?;
    let of = |title: &str| {
        let mut rows = told["items"].as_array()?.iter();
        let row = rows.find(|row| row["id"] == title)?;
        let mut values = row["values"].as_array()?.iter();
        let who = values.find(|value| value["name"] == "Who")?;
        who["value"]["people"][0]["display_name"].as_str()
    };
    assert_eq!(of(&stage.databases.seeds.0.to_string()), Some("you"));
    assert_eq!(of(&stage.databases.beds.0.to_string()), Some("@Someone"));

    // It may ask what is theirs, and nothing about anybody else: not by a name, an id or a group.
    let test = |value: &str| json!({ "filters": [{ "property": "Who", "is": "any_of", "value": [value] }] });
    let mine: Value = stage
        .asks(true, Method::POST, "/search", test("me"))
        .await?
        .json()?;
    assert_eq!(mine["count"], 1);
    for who in ["PERSON-ADMIN", "PERSON-NOBODY", &admin, &a.admin.email] {
        let refused = stage.asks(true, Method::POST, "/search", test(who)).await?;
        assert_eq!(
            refused.refused_as().context(who.to_owned())?,
            (403, ApiErrorCode::Forbidden)
        );
        let words = refused.error()?.message;
        ensure!(
            !words.contains("PERSON") && words.contains("`me`"),
            "{words}"
        );
    }
    let groups = stage
        .asks(true, Method::POST, "/search", json!({ "group_by": "Who" }))
        .await?;
    assert_eq!(groups.refused_as()?, (400, ApiErrorCode::BadRequest));
    stage.db.close().await
}
