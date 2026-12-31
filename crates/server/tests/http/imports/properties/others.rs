//! What another workspace cannot take over: it is told, and nothing that is there changes.

use anyhow::Result;
use serde_json::json;
use zettel_api::{BlockColor, ImportWarning as W};
use zettel_test_support::fixtures::{DatabaseWorld, Databases};

use super::super::support::Stage;
use super::archive::{Page, id, option, page, property, view, zip};
use super::{is_about_properties, somewhere, there};

/// What people read of every value.
const VALUES: &str = "SELECT p.title || ' ' || t.name || ' ' || coalesce(o.name || ' ' || o.color, v.text_value,
                             v.number_value::text, target.title, v.type)
                        FROM property_values v JOIN pages p ON p.id = v.page_id JOIN properties t ON t.id = v.property_id
                        LEFT JOIN property_options o ON o.id = v.option_id LEFT JOIN pages target ON target.id = v.target_page_id
                       WHERE v.workspace_id = $1::uuid ORDER BY 1";

async fn values(stage: &Stage) -> Result<Vec<String>> {
    let b = stage.world.b.id.0.to_string();
    let rows = stage.test_db.texts(VALUES, &[&b]).await?;
    Ok(rows.into_iter().flatten().collect())
}

async fn told(stage: &Stage, pages: Vec<Page>) -> Result<Vec<(W, u32)>> {
    let (_, _, told) = there(stage, somewhere(stage).await?, zip(pages)?).await?;
    let told = told
        .into_iter()
        .filter(|(word, _)| is_about_properties(*word));
    Ok(told.collect())
}

/// A property that is there with this name is used as it is, whatever the export says of it, and so is an option. Of another
/// kind it is another one.
#[tokio::test]
async fn a_property_that_is_there_is_used_and_not_changed() -> Result<()> {
    let stage = Stage::new().await?;
    let make = Databases::new(&stage.test_db, &stage.world.b);
    let status = make.property(None, "Státus", "select").await?;
    make.option(status, "Later", BlockColor::Grey).await?;
    make.option(status, "doing", BlockColor::Rose).await?;
    make.property(None, "Effort", "text").await?;
    let before = "SELECT t.name || ' ' || t.type || ' ' || coalesce((
                           SELECT string_agg(o.name || ' ' || o.color, ', ' ORDER BY o.position) FROM property_options o
                            WHERE o.property_id = t.id), '')
                    FROM properties t WHERE t.database_id IS NULL ORDER BY t.name";

    let options = [
        option(30, "Doing", "blue"),
        option(31, "Done", "green"),
        option(32, "Never", "grey"),
    ];
    let theirs = property(20, "STATUS", "select").options(&options);
    let effort = property(21, "Effort", "number");
    let by_effort = json!([{ "property": id(21), "is": "above", "value": 2 }]);
    let mut table = view(60, "Table");
    table["filters"] = by_effort;
    table["sorts"] = json!([{ "property": id(21), "direction": "ascending" }]);
    table["hidden"] = json!([id(21), id(20)]);
    let mut board = view(61, "Board");
    board["layout"] = json!("board");
    board["group_by"] = json!(id(20));
    // It is hidden there, so the workspace has it from now on.
    board["folded"] = json!([id(31)]);
    let pages = vec![
        page(1, None, "Garden").database(&[theirs.clone(), effort.clone()], &[table, board]),
        page(2, Some(1), "Seeds")
            .value(&theirs, json!({ "option": option(30, "Doing", "blue") }))
            .value(&effort, json!({ "number": 3 })),
        page(3, None, "Beside").value(&effort, json!({ "number": 4 })),
    ];
    assert_eq!(
        told(&stage, pages).await?,
        // The column and two values; the option; a filter, a sort and what is hidden.
        [
            (W::PropertyTaken, 3),
            (W::OptionAdded, 1),
            (W::ViewPartsLeftOut, 3)
        ]
    );
    assert_eq!(values(&stage).await?, ["Seeds Státus doing rose"]);
    assert_eq!(
        stage.texts(before).await?,
        [
            "Effort text ",
            "Státus select Later grey, doing rose, Done green"
        ]
    );
    let hidden = "SELECT name || ' ' || coalesce(jsonb_array_length(setup -> 'hidden'), 0) || ' ' ||
                         coalesce(jsonb_array_length(setup -> 'folded'), 0) FROM database_views ORDER BY position";
    assert_eq!(stage.texts(hidden).await?, ["Table 1 0", "Board 0 1"]);
    stage.end().await
}

/// People, and pages that are nowhere. The rest of the value is there, and of a filter as well.
#[tokio::test]
async fn whoever_and_whatever_is_not_here_is_counted() -> Result<()> {
    let stage = Stage::new().await?;
    let importer = stage.world.both.id.0.to_string();
    // Somebody who is a member here as well: the file could say of anybody that they are.
    let other = stage.world.b.owner.id.0.to_string();
    let who = property(20, "Who", "person").of(1);
    let with = property(21, "Goes with", "relation").of(1).relates_to(99);
    let lost = property(22, "Shelf", "text").of(98);
    let person = |id: &str| json!({ "user_id": id, "display_name": "Ana" });
    let related =
        |number: u32| json!({ "id": id(number), "title": "A page", "icon": null, "state": "live" });
    let mut table = view(60, "Table");
    table["filters"] = json!([
        { "property": id(20), "is": "any_of", "value": ["me", other] },
        { "property": id(20), "is": "any_of", "value": [other] },
        { "property": id(21), "is": "any_of", "value": [id(3), id(99)] },
        { "field": "created_by", "is": "none_of", "value": [other] },
        { "property": id(77), "is": "filled" },
    ]);
    table["folded"] = json!([other, "none"]);
    table["group_by"] = json!(id(20));
    table["in_part"] = json!(true);
    let pages = vec![
        page(1, None, "Garden").database(&[who.clone(), with.clone()], &[table]),
        page(2, Some(1), "Seeds")
            .value(
                &who,
                json!({ "people": [person(&importer), person(&other)] }),
            )
            .value(
                &with,
                json!({ "pages": [related(3), related(99)], "has_hidden": true }),
            )
            .value(&lost, json!({ "text": "Seven" })),
        page(3, Some(1), "Beds").value(&who, json!({ "people": [person(&other)] })),
    ];
    assert_eq!(
        told(&stage, pages).await?,
        [
            // Two values, and three filters.
            (W::PeopleInValuesLeftOut, 5),
            // A page in a value and one in a filter, what the export could not show, and what the relation offers.
            (W::RelationsLeftOut, 4),
            (W::PropertyWithoutDatabase, 1),
            // Three filters, a group, and what the export could not show.
            (W::ViewPartsLeftOut, 5),
        ]
    );
    assert_eq!(
        values(&stage).await?,
        [
            "Seeds Goes with Beds",
            "Seeds Shelf Seven",
            "Seeds Who person"
        ]
    );
    let filters = "SELECT string_agg((it -> 'value')::text, ' ') FROM database_views, jsonb_array_elements(setup -> 'filters') AS it";
    let filters = stage.texts(filters).await?.concat();
    assert!(
        filters.contains("\"me\"") && !filters.contains(&other),
        "{filters}"
    );
    let theirs = "SELECT count(*)::text FROM property_values WHERE person_id = (SELECT id FROM users WHERE display_name <> 'Both' LIMIT 1)";
    assert_eq!(stage.count(theirs).await?, 0);
    stage.end().await
}

/// **An id in a file is nobody's here.** One of a property, of an option or of a database that is there, in a workspace that
/// whoever writes the file is in or not, leads to none of them.
#[tokio::test]
async fn the_ids_of_what_is_there_lead_nowhere() -> Result<()> {
    let stage = Stage::new().await?;
    let world = DatabaseWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    let there = "SELECT md5(string_agg(line, '' ORDER BY line)) FROM (
           SELECT t::text AS line FROM properties t WHERE name <> 'Mine' UNION ALL SELECT o::text FROM property_options o UNION ALL
           SELECT v::text FROM property_values v WHERE text_value IS DISTINCT FROM 'Mine' UNION ALL
           SELECT c::text FROM database_columns c WHERE database_id IN (SELECT id FROM pages WHERE title <> 'Mine') UNION ALL
           SELECT v::text FROM database_views v WHERE name <> 'Mine') all_of_it";
    let before = stage.texts(there).await?;
    let ledger = world.ledger.0.to_string();
    let mine = property(20, "Mine", "text")
        .with("id", json!(world.amount))
        .with("home", json!("database"))
        .with("database_id", json!(ledger));
    let mut theirs = view(60, "Mine");
    theirs["id"] = json!(world.book);
    theirs["filters"] =
        json!([{ "property": world.status, "is": "any_of", "value": [world.doing] }]);
    let offers = property(21, "Mine", "relation")
        .of(1)
        .with("relates_to", json!(ledger));
    let pages = vec![
        page(1, None, "Mine").database(&[mine.clone(), offers], &[theirs]),
        page(2, Some(1), "Row").value(&mine, json!({ "text": "Mine" })),
    ];
    let told = told(&stage, pages).await?;
    assert_eq!(
        told,
        [
            (W::RelationsLeftOut, 1),
            (W::PropertiesLeftOut, 1),
            (W::ViewPartsLeftOut, 1)
        ]
    );
    assert_eq!(values(&stage).await?, ["Row Mine Mine"]);
    assert_eq!(stage.texts(there).await?, before);
    stage.end().await
}
