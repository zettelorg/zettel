//! What a link that shows values tells of a database: its views, its rows and what they have, as far as the link shows that, and
//! nothing that says there is more. That no route names something else is in `crates/server/tests/http/leaks/visitors.rs`.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, GroupKey, PageId, PartOf, PublicLinkSecret, PublicReach, PublicRowList, ViewId,
};
use zettel_db::SecretHash;
use zettel_db::public::Visitor;
use zettel_db::rows::VisitedRows;
use zettel_test_support::fixtures::{Databases, PublicLinks, Stored};

use crate::properties::Stage;
use crate::support::refused_as;

/// Somebody who has a link of `page`.
async fn visitor(stage: &Stage, page: PageId, shows: PublicReach) -> Result<Visitor> {
    let a = &stage.world.a;
    let links = PublicLinks::new(&stage.test_db, a);
    let secret = links.publish(page, &a.owner, shows).await?;
    let secret = SecretHash::of(&PublicLinkSecret::try_from(secret)?);
    Ok(stage.db.visitor(&secret).await?)
}

/// A view of `tasks` with this setup.
async fn view(stage: &Stage, setup: Value) -> Result<ViewId> {
    let databases = Databases::new(&stage.test_db, &stage.world.a);
    let setup = serde_json::from_value(setup)?;
    databases.view(stage.made.tasks, "Another", &setup).await
}

fn first(view: ViewId) -> VisitedRows {
    VisitedRows {
        view,
        group: None,
        today: None,
        part: PartOf::default(),
    }
}

fn titles(rows: &PublicRowList) -> Vec<&str> {
    rows.items.iter().map(|row| row.title.as_str()).collect()
}

#[tokio::test]
async fn a_link_shows_no_columns_and_no_values_until_somebody_says_so() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    for shows in [PublicReach::Page, PublicReach::PageAndBelow] {
        let visitor = visitor(&stage, made.tasks, shows).await?;
        let database = stage.db.visited_database(&visitor, made.tasks).await?;
        assert_eq!(database, None);
        let asked = first(made.table);
        let rows = stage.db.visited_rows(&visitor, made.tasks, &asked);
        assert_eq!(refused_as(rows.await), Some(ApiErrorCode::NotFound));
        let values = stage.db.visited_values(&visitor, made.seeds, made.tasks);
        assert_eq!(values.await?, []);
    }
    // With one that does, what it does not show is not there, and a page that is none is no database.
    let with_values = visitor(&stage, made.tasks, PublicReach::PageBelowAndValues).await?;
    for (page, view) in [
        (made.reading, made.shelf),
        (made.seeds, made.table),
        (made.tasks, made.shelf),
    ] {
        let asked = first(view);
        let rows = stage.db.visited_rows(&with_values, page, &asked);
        assert_eq!(refused_as(rows.await), Some(ApiErrorCode::NotFound));
    }
    // A row that was shared by itself: its columns are those of a database that the link does not show.
    let alone = visitor(&stage, made.seeds, PublicReach::PageBelowAndValues).await?;
    let values = stage.db.visited_values(&alone, made.seeds, made.tasks);
    assert_eq!(values.await?, []);
    stage.end().await
}

/// The row names a page that the link shows, one that is restricted, and one that is somewhere else; and a person.
#[tokio::test]
async fn a_row_has_what_the_link_shows_and_nothing_says_that_there_is_more() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let visitor = visitor(&stage, made.tasks, PublicReach::PageBelowAndValues).await?;
    let named = stage.db.visited_values(&visitor, made.seeds, made.tasks);
    let named = serde_json::to_value(named.await?)?;
    let option = |name: &str, color: &str| json!({ "name": name, "color": color });
    let beds =
        json!({ "page_id": made.beds, "title": "Dig the beds", "icon": null, "kind": "page" });
    let member: String = stage
        .stored("SELECT display_name FROM users u JOIN memberships m ON m.user_id = u.id JOIN property_values v ON v.person_id = u.id LIMIT 1")
        .await?
        .pop()
        .context("nobody")?;
    let expected = json!([
        { "name": "Status", "value": { "kind": "select", "option": option("Doing", "blue") } },
        { "name": "Kind", "value": { "kind": "multi_select", "options": [option("Orchard", "green"), option("House", "grey")] } },
        { "name": "Estimate", "value": { "kind": "number", "number": 2.5 } },
        { "name": "Paid", "value": { "kind": "checkbox", "ticked": true } },
        { "name": "Due", "value": { "kind": "date", "day": "2026-05-01", "last_day": "2026-05-03" } },
        { "name": "Remarks", "value": { "kind": "text", "text": "Ask Ana first" } },
        { "name": "Shop", "value": { "kind": "url", "url": "https://example.org/seeds" } },
        { "name": "Who", "value": { "kind": "person", "people": [member] } },
        { "name": "Goes with", "value": { "kind": "relation", "pages": [beds] } },
        { "name": "Priority", "value": { "kind": "select", "option": option("High", "rose") } },
    ]);
    assert_eq!(named, expected);
    // One that names only what is hidden has no value at all.
    let databases = Databases::new(&stage.test_db, &stage.world.a);
    databases
        .value(made.beds, made.related, Stored::Page(made.payroll))
        .await?;
    let other = stage.db.visited_values(&visitor, made.beds, made.tasks);
    let other = other.await?;
    assert!(other.iter().all(|it| it.name.as_str() != "Goes with"));
    stage.end().await
}

#[tokio::test]
async fn a_view_has_its_columns_its_order_and_the_rows_that_the_link_shows() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let visitor = visitor(&stage, made.tasks, PublicReach::PageBelowAndValues).await?;
    let sorted = json!({
        "sorts": [{ "property": made.due, "direction": "descending" }],
        "column_order": [made.due, made.status], "hidden": [made.notes, made.who],
        "widths": [{ "field": "title", "width": 300 }, { "property": made.due, "width": 120 }],
    });
    let sorted = view(&stage, sorted).await?;
    let database = stage.db.visited_database(&visitor, made.tasks).await?;
    let views = database.context("it shows values")?.views;
    let names: Vec<_> = views.iter().map(|view| view.name.as_str()).collect();
    assert_eq!(names, ["All tasks", "By status", "Another"]);
    let view = serde_json::to_value(&views[2])?;
    assert_eq!(view["title_width"], 300);
    assert_eq!(view["columns"][0]["name"], "Due");
    assert_eq!(view["columns"][0]["width"], 120);
    let columns = view["columns"].as_array().context("no columns")?;
    let columns: Vec<_> = columns
        .iter()
        .filter_map(|it| it["name"].as_str())
        .collect();
    assert_eq!(
        columns,
        [
            "Due",
            "Status",
            "Kind",
            "Estimate",
            "Paid",
            "Shop",
            "Goes with",
            "Priority"
        ]
    );
    // What it asks of its rows is not said.
    assert!(view.get("sorts").is_none() && view.get("filters").is_none());

    // The restricted row and the one in the trash are in no count, and a part ends with the id of a row and not with what that is
    // sorted by.
    let mut asked = first(sorted);
    asked.part = serde_json::from_value(json!({ "limit": 1 }))?;
    let rows = stage.db.visited_rows(&visitor, made.tasks, &asked).await?;
    assert_eq!((titles(&rows), rows.count), (vec!["Dig the beds"], 2));
    assert_eq!(rows.next, Some(made.beds));
    asked.part.after = rows.next;
    let rows = stage.db.visited_rows(&visitor, made.tasks, &asked).await?;
    assert_eq!((titles(&rows), rows.next), (vec!["Order seeds"], None));
    asked.part.after = Some(made.payroll);
    let rows = stage.db.visited_rows(&visitor, made.tasks, &asked).await;
    assert_eq!(refused_as(rows), Some(ApiErrorCode::NotFound));
    stage.end().await
}

/// A filter that names something hidden finds nothing by it: no row is there, or missing, because of what the visitor may not know.
#[tokio::test]
async fn a_filter_by_something_hidden_is_told_by_no_row() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let visitor = visitor(&stage, made.tasks, PublicReach::PageBelowAndValues).await?;
    let both = vec!["Order seeds", "Dig the beds"];
    let member = stage.world.a.member.id;
    for (test, expected) in [
        (
            json!({ "property": made.related, "is": "any_of", "value": [made.payroll] }),
            vec![],
        ),
        (
            json!({ "property": made.related, "is": "none_of", "value": [made.payroll] }),
            both.clone(),
        ),
        (
            json!({ "property": made.related, "is": "any_of", "value": [made.beds] }),
            vec!["Order seeds"],
        ),
        // They are nobody here.
        (
            json!({ "property": made.who, "is": "any_of", "value": ["me"] }),
            vec![],
        ),
        (
            json!({ "property": made.who, "is": "any_of", "value": [member] }),
            vec!["Order seeds"],
        ),
        // Who has made a page is not told to them anywhere.
        (json!({ "field": "created_by", "is": "filled" }), vec![]),
        (
            json!({ "property": made.status, "is": "any_of", "value": [made.waiting] }),
            vec!["Dig the beds"],
        ),
        (
            json!({ "property": made.notes, "is": "contains", "value": "ask" }),
            vec!["Order seeds"],
        ),
    ] {
        let view = view(&stage, json!({ "filters": [test] })).await?;
        let rows = stage
            .db
            .visited_rows(&visitor, made.tasks, &first(view))
            .await?;
        assert_eq!(titles(&rows), expected, "{test}");
        assert_eq!(rows.count as usize, expected.len());
    }
    stage.end().await
}

#[tokio::test]
async fn groups_are_those_of_rows_that_the_link_shows_and_no_person_is_an_id() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let visitor = visitor(&stage, made.tasks, PublicReach::PageBelowAndValues).await?;
    let rows = stage
        .db
        .visited_rows(&visitor, made.tasks, &first(made.board))
        .await?;
    let groups: Vec<_> = rows
        .groups
        .iter()
        .map(|it| (it.name.as_deref(), it.count))
        .collect();
    // `payroll` is being done as well, and there is an option that only a row in the trash has.
    assert_eq!(groups, [(Some("Doing"), 1), (Some("Waiting"), 1)]);
    let mut asked = first(made.board);
    asked.part.after = Some(made.beds);
    let refused = stage.db.visited_rows(&visitor, made.tasks, &asked).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));

    let by_people = view(&stage, json!({ "layout": "board", "group_by": made.who })).await?;
    let groups = async || {
        let asked = first(by_people);
        let rows = stage.db.visited_rows(&visitor, made.tasks, &asked);
        anyhow::Ok(rows.await?.groups)
    };
    let found = groups().await?;
    assert_eq!((found.len(), found[1].name.as_deref()), (2, None));
    let member = stage.world.a.member.id.0.to_string();
    let key = String::from(found[0].group);
    assert!(found[0].name.is_some() && key != member, "{found:?}");
    assert_eq!(groups().await?, found, "the same each time");
    let only = async |group: &str| {
        let mut asked = first(by_people);
        asked.group = Some(GroupKey::try_from(group.to_owned())?);
        let rows = stage.db.visited_rows(&visitor, made.tasks, &asked).await?;
        anyhow::Ok(titles(&rows).join(", "))
    };
    assert_eq!(only(&key).await?, "Order seeds");
    // An id that somebody knows from elsewhere says nothing about who that is.
    assert_eq!(only(&member).await?, "");

    // Somebody who has left has no name any more, and is there all the same.
    let left = "DELETE FROM memberships WHERE user_id = $1::uuid";
    stage.test_db.run(left, &[&member]).await?;
    let found = groups().await?;
    assert_eq!((found[0].name.as_deref(), found[0].count), (None, 1));
    let values = stage.db.visited_values(&visitor, made.seeds, made.tasks);
    let values = serde_json::to_value(values.await?)?;
    let who = values.as_array().context("no list")?.iter();
    let who = who
        .clone()
        .find(|it| it["name"] == "Who")
        .context("nobody")?;
    assert_eq!(who["value"]["people"], json!([null]));
    stage.end().await
}
