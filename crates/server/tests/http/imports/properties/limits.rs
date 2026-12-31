//! A file that says more than there can be, or what goes with nothing. What there is room for is there, and the rest is counted.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ImportWarning as W, SaidValue};
use zettel_test_support::fixtures::Databases;

use super::super::support::Stage;
use super::archive::{Page, Property, id, option, page, property, view, zip};
use super::{is_about_properties, somewhere, there};

async fn told(stage: &Stage, pages: Vec<Page>) -> Result<Vec<(W, u32)>> {
    let (_, _, told) = there(stage, somewhere(stage).await?, zip(pages)?).await?;
    let told = told
        .into_iter()
        .filter(|(word, _)| is_about_properties(*word));
    Ok(told.collect())
}

const COUNTS: &str = "SELECT 'columns ' || count(*) FROM database_columns UNION ALL
                      SELECT 'views ' || count(*) FROM database_views UNION ALL
                      SELECT 'options ' || count(*) FROM property_options UNION ALL
                      SELECT 'things ' || count(*) FROM property_values WHERE option_id IS NOT NULL OR target_page_id IS NOT NULL";

#[tokio::test]
async fn more_than_a_database_can_have_is_counted() -> Result<()> {
    let stage = Stage::new().await?;
    let options: Vec<Value> = (0..505)
        .map(|nth| option(1_000 + nth, &format!("Option {nth}"), "blue"))
        .collect();
    let kinds = property(20, "Kinds", "multi_select")
        .of(1)
        .options(&options);
    let mut columns: Vec<Property> = (0..104)
        .map(|nth| property(100 + nth, &format!("Column {nth}"), "text").of(1))
        .collect();
    // One name twice, but for its case and accents, and one property twice.
    columns.insert(1, property(300, "CÓLUMN 0", "number").of(1));
    columns.insert(2, property(100, "Another", "text").of(1));
    columns.insert(3, kinds.clone());
    let mut first = view(500, "First");
    let tests = |count: usize| vec![json!({ "field": "title", "is": "filled" }); count];
    first["filters"] = json!(tests(49));
    first["filter_groups"] =
        json!([{ "fits": "any", "filters": tests(3) }, { "fits": "any", "filters": tests(1) }]);
    first["sorts"] = json!(vec![json!({ "field": "title" }); 5]);
    // It would ask for something that no text has.
    first["column_order"] = json!(vec![id(100); 300]);
    let views = [
        vec![first],
        (0..52).map(|nth| view(501 + nth, "More")).collect(),
    ]
    .concat();
    let too_many: Vec<&Value> = options.iter().take(SaidValue::MAX_IN_A_CELL + 2).collect();
    let pages = vec![
        page(1, None, "Garden").database(&columns, &views),
        page(2, Some(1), "Seeds")
            .value(&kinds, json!({ "options": too_many }))
            // It has no such option, and there is no room for it.
            .value(
                &kinds,
                json!({ "options": [option(1_504, "Option 504", "blue")] }),
            ),
        page(3, Some(1), "Beds").value(
            &kinds,
            json!({ "options": [option(1_504, "Option 504", "blue")] }),
        ),
    ];
    let told = told(&stage, pages).await?;
    assert_eq!(
        told,
        [
            // 2 columns with the name of another or its id, and 5 beyond the hundredth; 3 views; 2 options in a cell, a second
            // value, one option without room, and the 5 that there was none for.
            (W::PropertiesLeftOut, 7 + 3 + 2 + 1 + 1 + 5),
            // Filters, sorts, and columns in their order.
            (W::ViewPartsLeftOut, 3 + 2 + 200),
        ]
    );
    assert_eq!(
        stage.texts(COUNTS).await?,
        ["columns 100", "views 50", "options 500", "things 100"]
    );
    let read = "SELECT jsonb_array_length(setup -> 'filters') || ' ' || jsonb_array_length(setup -> 'filter_groups') || ' ' ||
                       jsonb_array_length(setup -> 'sorts') FROM database_views WHERE name = 'First'";
    assert_eq!(stage.texts(read).await?, ["49 1 3"]);
    stage.end().await
}

/// A workspace has at most 500 properties. Those of a database are not among them.
#[tokio::test]
async fn a_full_workspace_gets_no_property_more() -> Result<()> {
    let stage = Stage::new().await?;
    let make = Databases::new(&stage.test_db, &stage.world.b);
    for number in 0..499 {
        make.property(None, &format!("Property {number}"), "text")
            .await?;
    }
    let all: Vec<Property> = ["Property 7", "New", "Newer"]
        .into_iter()
        .zip(20..)
        .map(|(name, number)| property(number, name, "text"))
        .collect();
    let mut row = page(2, Some(1), "Seeds");
    for property in &all {
        row = row.value(property, json!({ "text": "Yes" }));
    }
    let own = property(30, "Own", "number").of(1);
    let columns = [all.clone(), vec![own]].concat();
    let garden = page(1, None, "Garden").database(&columns, &[]);
    let told = told(&stage, vec![garden, row]).await?;
    // The column, and the value.
    assert_eq!(told, [(W::PropertiesLeftOut, 2)]);
    let names = "SELECT t.name FROM database_columns c JOIN properties t ON t.id = c.property_id ORDER BY c.position";
    assert_eq!(stage.texts(names).await?, ["Property 7", "New", "Own"]);
    stage.end().await
}

/// None of it is anything here, and the page and everything beside it are there.
#[tokio::test]
async fn what_goes_with_nothing_is_counted_and_harms_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let notes = property(20, "Notes", "text").of(1);
    let due = property(21, "Due", "date").of(1);
    let site = property(22, "Site", "url").of(1);
    let tags = property(23, "tags", "text");
    let mut strange = view(60, "Strange");
    strange["filters"] = json!([
        { "property": id(20), "is": "above", "value": 3 },
        { "property": id(20), "field": "title", "is": "filled" },
        { "is": "filled" },
        { "property": "Notes", "is": "filled" },
        { "property": id(20), "is": "filled" },
    ]);
    strange["group_by"] = json!(id(20));
    strange["folded"] = json!([id(77), "true"]);
    let garden = page(1, None, "Garden").database(
        &[notes.clone(), due.clone(), site.clone(), tags],
        &[strange],
    );
    let mut seeds = page(2, Some(1), "Seeds")
        .value(&notes, json!({ "kind": "number", "number": 3 }))
        .value(
            &due,
            json!({ "day": "2026-05-03", "last_day": "2026-05-01" }),
        )
        .value(&site, json!({ "url": format!("zettel:page/{}", id(99)) }));
    // A kind that only a later version knows.
    if let Value::Array(all) = &mut seeds.json["properties"] {
        all.push(json!({ "id": id(40), "name": "Sum", "kind": "formula", "home": "workspace", "value": null }));
    }
    let beds = page(3, Some(1), "Beds").value(&notes, json!({ "text": "Dig" }));
    let told = told(&stage, vec![garden, seeds, beds]).await?;
    assert_eq!(
        told,
        [
            // The workspace calls its tags so.
            (W::PropertyTaken, 1),
            (W::PropertiesLeftOut, 3),
            (W::ViewPartsLeftOut, 5),
        ]
    );
    let values = "SELECT p.title || ' ' || v.text_value FROM property_values v JOIN pages p ON p.id = v.page_id";
    assert_eq!(stage.texts(values).await?, ["Beds Dig"]);
    stage.end().await
}
