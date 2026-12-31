//! What pages have values of, and what a database is made of, are in the files for Zettel as the API says them.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use utoipa::PartialSchema;
use zettel_api::{ExportFormat, PageProperty, PropertyKind, PropertyValue};
use zettel_export::{DatabaseRecord, PageRecord};

use crate::support::{Setting, Sheet, page_id, unpacked, user_id, written};

pub(crate) fn uuid(number: u128) -> String {
    uuid::Uuid::from_u128(number).to_string()
}

/// A property with its value, as the API writes both.
fn property(number: u128, kind: &str, value: &Value) -> Value {
    let mut property = json!({
        "id": uuid(number), "name": format!("The {kind}"), "kind": kind,
        "home": "database", "database_id": uuid(1),
    });
    if kind.ends_with("select") {
        property["options"] = json!([option()]);
    }
    let mut value = value.clone();
    value["kind"] = kind.into();
    property["value"] = value;
    property
}

fn option() -> Value {
    json!({ "id": uuid(80), "name": "Doing", "color": "blue" })
}

/// One of every kind. The last one has no value: a column is there all the same.
pub(crate) fn values() -> Vec<PageProperty> {
    let related = json!({ "id": uuid(3), "title": "Dig the beds", "icon": null, "state": "live" });
    let mut all: Vec<Value> = [
        ("text", json!({ "text": "Rows of \"three\"" })),
        ("url", json!({ "url": "https://example.org/seeds" })),
        ("number", json!({ "number": -2.5 })),
        ("checkbox", json!({ "ticked": true })),
        (
            "date",
            json!({ "day": "2026-05-01", "last_day": "2026-05-03" }),
        ),
        ("select", json!({ "option": option() })),
        ("multi_select", json!({ "options": [option()] })),
        (
            "tags",
            json!({ "tags": [{ "id": uuid(81), "name": "garden", "color": "green" }] }),
        ),
        (
            "person",
            json!({ "people": [{ "user_id": user_id(9), "display_name": "Ana" }] }),
        ),
        (
            "relation",
            json!({ "pages": [related], "has_hidden": true }),
        ),
    ]
    .iter()
    .zip(20_u128..)
    .map(|((kind, value), number)| property(number, kind, value))
    .collect();
    let mut nothing = property(40, "text", &json!({}));
    nothing["value"] = Value::Null;
    all.push(nothing);
    serde_json::from_value(Value::Array(all)).unwrap()
}

pub(crate) fn database() -> DatabaseRecord {
    let status = json!({
        "id": uuid(25), "name": "Status", "kind": "select", "options": [option()],
        "home": "database", "database_id": uuid(1),
    });
    let test = json!({ "property": uuid(25), "is": "any_of", "value": [uuid(80)] });
    let view = json!({
        "id": uuid(60), "name": "Board", "layout": "board", "group_by": uuid(25), "date_property": null,
        "fits": "any", "filters": [test], "filter_groups": [{ "fits": "all", "filters": [test] }],
        "sorts": [{ "field": "title", "direction": "ascending" }], "column_order": [uuid(25)], "hidden": [],
        "widths": [{ "field": "title", "width": 320 }], "folded": ["none"],
        "version": uuid(61), "in_part": false,
    });
    serde_json::from_value(json!({ "columns": [status], "views": [view] })).unwrap()
}

/// A new kind of property has to get its example in [`values`].
#[test]
fn there_is_an_example_of_every_kind_of_property() {
    let written = serde_json::to_value(PropertyKind::schema()).unwrap();
    let kinds: BTreeSet<_> = written["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| kind.as_str().unwrap().to_owned())
        .collect();
    let shown: BTreeSet<_> = values()
        .iter()
        .map(|property| serde_json::to_value(property.kind).unwrap())
        .map(|kind| kind.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(shown, kinds);
    let unlike = |it: &&PageProperty| match &it.value {
        Some(value) => serde_json::to_value(value).unwrap()["kind"] != json!(it.kind),
        None => false,
    };
    assert_eq!(values().iter().find(unlike), None);
    assert!(matches!(
        values()[0].value,
        Some(PropertyValue::Text { .. })
    ));
}

fn record(json: &[u8]) -> PageRecord {
    serde_json::from_slice(json).unwrap()
}

#[test]
fn a_database_and_the_values_of_its_rows_are_read_back() {
    let mut garden = Sheet::new(1, None, "Garden", Vec::new());
    garden.database = Some(database());
    let mut seeds = Sheet::new(2, Some(1), "Order seeds", Vec::new());
    seeds.properties = values();
    let sheets = [
        garden,
        seeds,
        Sheet::new(3, Some(1), "Dig the beds", Vec::new()),
    ];
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let entries = unpacked(&written(&Setting::new(format), &sheets));
        let entry = |page: u128| {
            let name = format!("zettel/pages/{}.json", page_id(page).0);
            &entries.iter().find(|(entry, _)| *entry == name).unwrap().1
        };
        let [garden, seeds, beds] = [1, 2, 3].map(|page| record(entry(page)));
        assert_eq!(
            (garden.database, garden.properties),
            (Some(database()), Vec::new())
        );
        assert_eq!(
            (seeds.database.is_none(), &seeds.properties),
            (true, &values())
        );
        assert_eq!(beds.properties, Vec::new());

        // A server up to 0.3.0 wrote neither field. Its files are read as they are.
        let mut older: Value = serde_json::from_slice(entry(3)).unwrap();
        for field in ["properties", "database"] {
            older.as_object_mut().unwrap().remove(field).unwrap();
        }
        let older = serde_json::to_vec(&older).unwrap();
        assert_eq!(record(&older), beds);
    }
}
