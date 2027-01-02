//! What pages have of their properties: every kind, by names and by ids, and for whom.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, ApiErrorCode, Grantee, PageId, TokenScope, ValueEdit};
use zettel_db::{DbError, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::{Databases, Tree};

use super::{Stage, edits, set};
use crate::support::{program, refused_as, token_scope};

const ALL: &str =
    "SELECT to_jsonb(v)::text FROM property_values v ORDER BY page_id, property_id, slot";

async fn change(stage: &Stage, by: &Scope, page: PageId, body: Value) -> Result<Value> {
    let changed = stage.db.change_page_values(by, page, &edits(body)?).await?;
    Ok(serde_json::to_value(changed)?)
}

/// What such a change is refused as, after which everything is as it was.
async fn refused(
    stage: &Stage,
    by: &Scope,
    page: PageId,
    edits: &[ValueEdit],
) -> Result<(ApiErrorCode, String)> {
    let before = stage.stored(ALL).await?;
    let refused = stage.db.change_page_values(by, page, edits).await;
    let words = refused.as_ref().err().map(DbError::to_string);
    let code = refused_as(refused).context("it was let through")?;
    assert_eq!(stage.stored(ALL).await?, before);
    Ok((code, words.unwrap_or_default()))
}

/// Every kind there is, on a row that has none of them, and back again with the `was` of the answer.
#[tokio::test]
async fn a_value_of_every_kind_is_stored_and_undone() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let before = stage.values(member, made.beds).await?;
    let new = json!({
        "status": "doing",
        "Kind": ["House", made.garden],
        "Estimate": -0.5,
        "Paid": true,
        "Due": "2026-05-01/2026-05-04",
        "Remarks": "  Two\r\nlines ",
        "Shop": "https://example.org/spade",
        "Who": ["me", stage.world.a.admin.email],
        "Goes with": [made.seeds],
        "Priority": made.low,
    });
    let changed = change(&stage, member, made.beds, json!({ "values": new })).await?;
    let now = stage.values(member, made.beds).await?;
    assert_eq!(now["Status"]["option"]["name"], "Doing");
    let kinds: Vec<_> = now["Kind"]["options"]
        .as_array()
        .context("a list")?
        .iter()
        .map(|it| &it["name"])
        .collect();
    assert_eq!(kinds, ["Orchard", "House"], "in the order of the property");
    assert_eq!(now["Estimate"], json!({ "kind": "number", "number": -0.5 }));
    assert_eq!(now["Paid"], json!({ "kind": "checkbox", "ticked": true }));
    let due = json!({ "kind": "date", "day": "2026-05-01", "last_day": "2026-05-04" });
    assert_eq!(now["Due"], due);
    assert_eq!(now["Remarks"]["text"], "Two\nlines");
    assert_eq!(now["Shop"]["url"], "https://example.org/spade");
    assert_eq!(now["Who"]["people"].as_array().map(Vec::len), Some(2));
    assert_eq!(now["Goes with"]["pages"][0]["title"], "Order seeds");
    assert_eq!(now["Priority"]["option"]["name"], "Low");
    // The answer says the same of each, in the order of their names.
    for value in changed["values"].as_array().context("a list")? {
        let name = value["name"].as_str().context("a name")?;
        assert_eq!(value["value"], now[name], "{name}");
    }

    let undone = change(&stage, member, made.beds, changed["was"].clone()).await?;
    assert_eq!(stage.values(member, made.beds).await?, before);
    // And that can be undone as well.
    change(&stage, member, made.beds, undone["was"].clone()).await?;
    assert_eq!(stage.values(member, made.beds).await?, now);
    stage.end().await
}

/// What is there already is no change: nothing is stored, and nobody is told.
#[tokio::test]
async fn the_same_twice_is_the_same_as_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let mut signals = stage.db.signals();
    let same = json!({
        "values": { "Status": "Doing", "Paid": true, "Kind": ["Orchard", "House"] },
        "add": { "Who": "me" },
        "remove": { "Goes with": [stage.pages.root] },
        // It is not that, and it is what is asked for.
        "expected": { "Status": "Waiting" },
    });
    let changed = change(&stage, member, made.seeds, same).await?;
    assert!(changed["was"].is_null(), "{changed}");
    let told = |signals: &mut tokio::sync::broadcast::Receiver<_>| -> Vec<WorkspaceSignal> {
        let commits = std::iter::from_fn(|| signals.try_recv().ok());
        let signals = commits.map(
            |commit: std::sync::Arc<zettel_db::Committed>| match &*commit {
                zettel_db::Committed::Workspace { signals, .. } => signals.clone(),
                zettel_db::Committed::Account(_) | zettel_db::Committed::Resync => Vec::new(),
            },
        );
        signals.flatten().collect()
    };
    assert_eq!(told(&mut signals), []);
    let other = json!({ "values": { "Status": "Waiting" }, "remove": { "Kind": "House" } });
    change(&stage, member, made.seeds, other).await?;
    // The page itself is as it was: only its values are to be read again.
    let list = stage.access(member, made.seeds).await?.list().effective();
    let page_ids = vec![made.seeds];
    assert_eq!(
        told(&mut signals),
        [WorkspaceSignal::Values { list, page_ids }]
    );
    stage.end().await
}

#[tokio::test]
async fn a_value_fits_its_property_or_nothing_is_changed() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    for (values, words) in [
        (
            json!({ "Estimate": "much" }),
            "\"Estimate\": it takes a number",
        ),
        (json!({ "Due": 3 }), "it takes a day"),
        (json!({ "Due": "tomorrow" }), "it takes a day"),
        (json!({ "Paid": "yes" }), "it takes `true` or `false`"),
        (
            json!({ "Status": "Done" }),
            "There are: \"Doing\", \"Waiting\", \"Finished\"",
        ),
        (
            json!({ "Status": ["Doing", "Waiting"] }),
            "it takes one option",
        ),
        (
            json!({ "Shop": "javascript:alert(1)" }),
            "it takes an address",
        ),
        (json!({ "Who": "Nobody" }), "nobody in this workspace"),
        (
            json!({ "Who": [stage.world.outsider.id] }),
            "you can see nobody",
        ),
        (
            json!({ "Goes with": ["Dig the beds"] }),
            "by its id or its address",
        ),
        (
            json!({ "Goes with": [made.entry] }),
            "you can see no such page",
        ),
        (json!({ "Genre": "Fiction" }), "you can see no property"),
        (
            json!({ made.genre.0.to_string(): "Fiction" }),
            "you can see no property",
        ),
        (
            json!({ made.removed.0.to_string(): "Eight" }),
            "you can see no property",
        ),
        (
            json!({ "Status": "Waiting", made.status.0.to_string(): "Doing" }),
            "named twice",
        ),
    ] {
        // With one more that is fine: all of it is changed, or nothing.
        let mut values = values;
        values["Remarks"] = "Something else".into();
        let (code, said) = refused(&stage, member, made.seeds, &set(values)?).await?;
        assert!(said.contains(words), "{said}");
        assert!(
            matches!(code, ApiErrorCode::BadRequest | ApiErrorCode::NotFound),
            "{code:?}"
        );
    }
    for wrong in [
        json!({ "add": { "Status": "Doing" } }),
        json!({ "remove": { "Remarks": "Ask" } }),
    ] {
        let (_, said) = refused(&stage, member, made.seeds, &edits(wrong)?).await?;
        assert!(said.contains("it holds one value"), "{said}");
    }
    stage.end().await
}

#[tokio::test]
async fn nothing_is_written_over_what_somebody_has_written_since() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    for (now, expected) in [
        (
            json!({ "Remarks": "Ask Ben" }),
            json!({ "Remarks": "Ask nobody" }),
        ),
        (json!({ "Status": "Waiting" }), json!({ "Status": "" })),
        (json!({ "Kind": [] }), json!({ "Kind": "Orchard" })),
        (json!({ "Due": "" }), json!({ "Due": "2026-05-01" })),
        (json!({ "Paid": false }), json!({ "Paid": false })),
    ] {
        let wrong = edits(json!({ "values": now, "expected": expected }))?;
        let (code, _) = refused(&stage, member, made.seeds, &wrong).await?;
        assert_eq!(code, ApiErrorCode::ValueChanged, "{now}");
    }
    let right = json!({
        "values": { "Remarks": "Ask Ben" }, "add": { "Kind": [] }, "remove": { "Kind": "House" },
        "expected": { "Remarks": "Ask Ana first", "Kind": ["house", "orchard"] },
    });
    change(&stage, member, made.seeds, right).await?;
    let values = stage.values(member, made.seeds).await?;
    assert_eq!(values["Remarks"]["text"], "Ask Ben");
    stage.end().await
}

/// `seeds` names a row that is the member's alone. Nobody else is told which, whoever changes the relation keeps it, and it
/// is no way to find out that it is there.
#[tokio::test]
async fn a_relation_never_names_what_its_reader_cannot_open() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    let of_owner = stage.values(owner, made.seeds).await?;
    let relation = &of_owner["Goes with"];
    assert_eq!(relation["has_hidden"], true);
    assert_eq!(relation["pages"].as_array().map(Vec::len), Some(2));
    assert!(!of_owner.to_string().contains(&made.payroll.0.to_string()));
    let cleared = change(
        &stage,
        owner,
        made.seeds,
        json!({ "values": { "Goes with": "" } }),
    )
    .await?;
    assert!(!cleared.to_string().contains(&made.payroll.0.to_string()));
    let left = &stage.values(&stage.member, made.seeds).await?["Goes with"];
    assert_eq!(left["pages"][0]["title"], "Payroll");
    assert_eq!(left["pages"][0]["kind"], "page");
    stage
        .db
        .turn_into_database(&stage.member, made.payroll)
        .await?;
    let left = &stage.values(&stage.member, made.seeds).await?["Goes with"];
    assert_eq!(left["pages"][0]["kind"], "database");
    assert_eq!(left["has_hidden"], false);
    let hidden = set(json!({ "Goes with": [made.payroll] }))?;
    let nowhere = set(json!({ "Goes with": [PageId::generate()] }))?;
    let (code, words) = refused(&stage, owner, made.seeds, &hidden).await?;
    let (same_code, other_words) = refused(&stage, owner, made.seeds, &nowhere).await?;
    assert_eq!(code, same_code);
    let without_ids = |words: &str| words.split('"').skip(2).collect::<String>();
    assert_eq!(without_ids(&words), without_ids(&other_words));
    // One in the trash is still named, and says so.
    Tree::new(&stage.test_db, &stage.world.a)
        .by(&stage.world.a.member)
        .trash(made.payroll)
        .await?;
    let left = &stage.values(&stage.member, made.seeds).await?["Goes with"];
    assert_eq!(left["pages"][0]["state"], "trashed");
    stage.end().await
}

/// A guest reads one row of a database that they cannot open: they know what the row has values of, and not that it is a row.
#[tokio::test]
async fn a_row_that_is_shared_alone_says_what_it_has_and_not_where_it_belongs() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, guest) = (&stage.made, &stage.guest);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let grantee = Grantee::User {
        user_id: stage.world.a.guest.id,
    };
    tree.grant(made.payroll_list, grantee, AccessLevel::Edit)
        .await?;
    let access = stage.access(guest, made.payroll).await?;
    let shown = stage.db.page_properties(&access).await?.items;
    let names: Vec<_> = shown.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Remarks", "Status"]);
    for property in &shown {
        assert_eq!(property.home, zettel_api::PropertyHome::NotTold);
        assert_eq!(property.database_id, None);
    }
    // They can change what they see, and nothing that they do not know of.
    change(
        &stage,
        guest,
        made.payroll,
        json!({ "values": { "Status": "Waiting" } }),
    )
    .await?;
    for unknown in ["Estimate", "Priority", "Motto"] {
        let wrong = set(json!({ unknown: "" }))?;
        let (code, words) = refused(&stage, guest, made.payroll, &wrong).await?;
        assert_eq!(code, ApiErrorCode::BadRequest);
        let others = words.split("There are").nth(1).context("which there are")?;
        assert!(
            !others.contains("Estimate") && !others.contains("Motto"),
            "{words}"
        );
    }
    // Nor do they learn who is here.
    let by_name = set(json!({ "Status": "Doing" }))?;
    stage
        .db
        .change_page_values(guest, made.payroll, &by_name)
        .await?;
    stage.end().await
}

/// Any page can have a value of a property of the workspace, for whoever knows them. A program for one space does not.
#[tokio::test]
async fn a_page_has_values_of_the_workspace_and_a_confined_program_does_not_see_them_all()
-> Result<()> {
    let stage = Stage::new().await?;
    let (made, a) = (&stage.made, &stage.world.a);
    let page = stage.pages.child;
    let priority = json!({ "values": { "Priority": "High", "Motto": "Go on" } });
    change(&stage, &stage.member, page, priority).await?;
    let secret = a.space_token(
        &stage.test_db,
        &a.member,
        TokenScope::Write,
        stage.pages.team.id,
    );
    let confined = program(&stage.db, a, secret.await?).await?;
    // It knows them by the page that has a value of them.
    change(
        &stage,
        &confined,
        page,
        json!({ "values": { "Motto": "" } }),
    )
    .await?;
    // What it has taken off it may put back there, and nowhere else. No other program of the member may.
    let gone = set(json!({ "Motto": "Come back" }))?;
    let (code, _) = refused(&stage, &confined, stage.pages.root, &gone).await?;
    assert_eq!(code, ApiErrorCode::BadRequest);
    let secret = a.space_token(
        &stage.test_db,
        &a.member,
        TokenScope::Write,
        stage.pages.team.id,
    );
    let another = program(&stage.db, a, secret.await?).await?;
    let (code, words) = refused(&stage, &another, page, &gone).await?;
    assert_eq!(code, ApiErrorCode::BadRequest);
    assert!(!words.contains("Motto\","), "{words}");
    stage.db.change_page_values(&confined, page, &gone).await?;
    // A token that only reads changes nothing, and a page in the trash cannot be changed.
    let reads = token_scope(&stage.test_db, &stage.db, a, &a.member, TokenScope::Read).await?;
    let (code, _) = refused(&stage, &reads, page, &gone).await?;
    assert_eq!(code, ApiErrorCode::Forbidden);
    let (code, _) = refused(&stage, &stage.member, made.dropped, &gone).await?;
    assert_eq!(code, ApiErrorCode::PageTrashed);
    let (code, _) = refused(&stage, &stage.guest, made.seeds, &gone).await?;
    assert_eq!(code, ApiErrorCode::NotFound);
    stage.end().await
}

/// The tags of the workspace are a property like any other: a new name makes one, and search hears of it.
#[tokio::test]
async fn tags_are_set_as_a_value() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let version = "SELECT search_version::text FROM pages WHERE title = 'Order seeds'";
    let before = stage.stored(version).await?;
    // The workspace has had no tag so far.
    let changed = change(
        &stage,
        member,
        made.seeds,
        json!({ "values": { "Tags": ["Garden", "Spring"] } }),
    );
    let changed = changed.await?;
    let tags = changed["values"][0]["value"]["tags"]
        .as_array()
        .context("tags")?
        .clone();
    let names: Vec<_> = tags.iter().map(|tag| &tag["name"]).collect();
    assert_eq!(names, ["Garden", "Spring"]);
    assert_ne!(stage.stored(version).await?, before);
    change(
        &stage,
        member,
        made.seeds,
        json!({ "remove": { "tags": "spring" } }),
    )
    .await?;
    let access = stage.access(member, made.seeds).await?;
    let left = stage.db.tags_on_page(&access).await?;
    assert_eq!(left.len(), 1);
    // They are not among its properties: they have a list of their own.
    assert!(stage.values(member, made.seeds).await?["Tags"].is_null());
    stage.end().await
}

#[tokio::test]
async fn a_cell_holds_a_hundred_things_and_no_more() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let make = Databases::new(&stage.test_db, &stage.world.a);
    let mut names = Vec::new();
    for n in 0..101 {
        let name = format!("Option {n}");
        make.option(made.kind, &name, zettel_api::BlockColor::Blue)
            .await?;
        names.push(name);
    }
    let all = json!({ "values": { "Kind": names[..100] } });
    change(&stage, member, made.beds, all).await?;
    let one_more = edits(json!({ "add": { "Kind": names[100] } }))?;
    let (code, _) = refused(&stage, member, made.beds, &one_more).await?;
    assert_eq!(code, ApiErrorCode::Conflict);
    let other_one = json!({ "add": { "Kind": names[100] }, "remove": { "Kind": names[0] } });
    change(&stage, member, made.beds, other_one).await?;
    stage.end().await
}
