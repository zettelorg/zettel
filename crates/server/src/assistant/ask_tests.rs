use serde_json::json;
use zettel_api::{BlockColor, OptionId, PropertyHome, PropertyId, PropertyOption};

use super::*;

fn column(name: &str, kind: PropertyKind, options: &[&str]) -> Property {
    let has_options = matches!(kind, PropertyKind::Select | PropertyKind::MultiSelect);
    let options = options.iter().map(|name| PropertyOption {
        id: OptionId::generate(),
        name: (*name).to_owned().try_into().unwrap(),
        color: BlockColor::Grey,
    });
    Property {
        id: PropertyId::generate(),
        name: name.to_owned().try_into().unwrap(),
        kind,
        options: has_options.then(|| options.collect()),
        relates_to: None,
        home: PropertyHome::Workspace,
        database_id: None,
    }
}

fn invoices() -> Vec<Property> {
    vec![
        column("Status", PropertyKind::Select, &["Open", "Paid"]),
        column("Amount", PropertyKind::Number, &[]),
        column("Due", PropertyKind::Date, &[]),
        column("Sent", PropertyKind::Checkbox, &[]),
        column("Who", PropertyKind::Person, &[]),
        column("For", PropertyKind::Relation, &[]),
        column("Notes", PropertyKind::Text, &[]),
        column("Kinds", PropertyKind::MultiSelect, &["House"]),
        column("Labels", PropertyKind::Tags, &[]),
        column("Address", PropertyKind::Url, &[]),
    ]
}

/// The page with the number 3 is the one that the model was shown.
fn shown(value: &Value) -> Option<PageId> {
    (value == "3").then(|| PageId(uuid::Uuid::nil()))
}

/// The only filter that is meant, as a request has it, with names in the place of ids.
fn meant(filter: &Value) -> Result<Value, String> {
    let columns = invoices();
    let asked = Asked {
        columns: &columns,
        page: &shown,
    };
    let question = asked.read(&json!({ "filters": [filter] }))?;
    let mut text = serde_json::to_string(&question.filters[0]).unwrap();
    for column in &columns {
        text = text.replace(&column.id.0.to_string(), column.name.as_str());
        for option in column.options.iter().flatten() {
            text = text.replace(&option.id.0.to_string(), option.name.as_str());
        }
    }
    Ok(serde_json::from_str(&text).unwrap())
}

#[test]
fn a_filter_is_said_in_few_words_and_means_what_its_column_can() {
    let nobody = uuid::Uuid::nil().to_string();
    for (column, is, values, fits, tests) in [
        (
            "status",
            "is",
            json!(["paid"]),
            "all",
            json!([["any_of", ["Paid"]]]),
        ),
        (
            "Status",
            "is_not",
            json!(["Paid", "Open"]),
            "all",
            json!([["none_of", ["Paid", "Open"]]]),
        ),
        (
            "Status",
            "empty",
            json!(null),
            "all",
            json!([["empty", null]]),
        ),
        (
            "Kinds",
            "contains",
            json!("House"),
            "all",
            json!([["any_of", ["House"]]]),
        ),
        (
            "Amount",
            "at least",
            json!([100]),
            "any",
            json!([["at_least", 100.0]]),
        ),
        (
            "Amount",
            ">",
            json!("99.5"),
            "any",
            json!([["above", 99.5]]),
        ),
        (
            "Amount",
            "between",
            json!(["1", "2"]),
            "all",
            json!([["at_least", 1.0], ["at_most", 2.0]]),
        ),
        (
            "Due",
            "before",
            json!(["today+7"]),
            "any",
            json!([["before", "today+7"]]),
        ),
        (
            "Due",
            "at_most",
            json!(["2026-12-31"]),
            "any",
            json!([["before", "2027-01-01"]]),
        ),
        (
            "Due",
            "at_least",
            json!(["today"]),
            "any",
            json!([["after", "today-1"]]),
        ),
        (
            "Due",
            "less",
            json!(["2026-12-31"]),
            "any",
            json!([["before", "2026-12-31"]]),
        ),
        (
            "Due",
            "between",
            json!(["today", "today+7"]),
            "all",
            json!([["within", "today/today+7"]]),
        ),
        (
            "Sent",
            "is",
            json!(["no"]),
            "any",
            json!([["exactly", false]]),
        ),
        ("Sent", "is", json!(true), "any", json!([["exactly", true]])),
        (
            "Sent",
            "empty",
            json!([]),
            "all",
            json!([["exactly", false]]),
        ),
        (
            "Who",
            "is",
            json!(["you"]),
            "all",
            json!([["any_of", ["me"]]]),
        ),
        (
            "For",
            "is",
            json!(["3"]),
            "all",
            json!([["any_of", [nobody]]]),
        ),
        // Of several, a text is one of them, or none.
        (
            "Notes",
            "is",
            json!(["a", "b"]),
            "any",
            json!([["exactly", "a"], ["exactly", "b"]]),
        ),
        (
            "Notes",
            "contains_not",
            json!(["a", "b"]),
            "all",
            json!([["lacks", "a"], ["lacks", "b"]]),
        ),
        (
            "Labels",
            "is",
            json!(["bills"]),
            "all",
            json!([["any_of", ["bills"]]]),
        ),
        (
            "Address",
            "contains",
            json!(["org"]),
            "any",
            json!([["contains", "org"]]),
        ),
    ] {
        let said = json!({ "column": column, "is": is, "values": values });
        let found = meant(&said).unwrap();
        assert_eq!(found["fits"], fits, "{said}");
        let filters = found["filters"].as_array().unwrap().iter();
        let filters: Vec<_> = filters.map(|it| json!([it["is"], it["value"]])).collect();
        assert_eq!(json!(filters), tests, "{said}");
    }
}

#[test]
fn what_every_row_has_is_a_column_as_well() {
    for (column, is, value, field) in [
        ("Title", "contains", "rent", "title"),
        ("Created", "after", "today-7", "created_at"),
        ("edited", "is", "today", "updated_at"),
        ("Created by", "is", "you", "created_by"),
    ] {
        let said = json!({ "column": column, "is": is, "values": [value] });
        assert_eq!(meant(&said).unwrap()["filters"][0]["field"], field);
    }
}

#[test]
fn a_wrong_call_is_told_what_would_be_right() {
    let columns = invoices();
    let asked = Asked {
        columns: &columns,
        page: &shown,
    };
    let filter = |column: &str, is: &str, values: Value| json!({ "filters": [{ "column": column, "is": is, "values": values }] });
    for (input, says) in [
        (
            filter("State", "is", json!(["Paid"])),
            "no column \"State\"",
        ),
        (
            filter("Status", "is", json!(["Unpaid"])),
            "one of: Open, Paid",
        ),
        (
            filter("Status", "less", json!(["Paid"])),
            "`is` or `is_not` and names",
        ),
        (
            filter("Status", "resembles", json!(["Paid"])),
            "no \"resembles\"",
        ),
        (filter("Status", "is", json!([])), "no `values`"),
        (
            filter("Amount", "more", json!(["much"])),
            "\"much\" is no number",
        ),
        (filter("Amount", "between", json!(["1"])), "two values"),
        (
            filter("Due", "before", json!(["next week"])),
            "2026-12-31, today or today+7",
        ),
        (filter("Due", "between", json!(["today"])), "two values"),
        (
            filter("Due", "at_most", json!(["9999-12-31"])),
            "end of the calendar",
        ),
        (
            filter("Sent", "is", json!(["perhaps"])),
            "neither yes nor no",
        ),
        (
            filter("Who", "is", json!(["Anna"])),
            "not told who \"Anna\" is",
        ),
        (
            filter("For", "is", json!(["7"])),
            "neither the number of a page",
        ),
        (
            json!({ "sort_by": "Kinds" }),
            "cannot be sorted by \"Kinds\"",
        ),
        (json!({ "count_by": "Who" }), "\"Who\" is another kind"),
        (json!({ "sum_of": "Status" }), "Only a column of numbers"),
        (json!({ "match": "some" }), "`all` or `any`"),
        (json!({ "rows": "all" }), "not what the tool takes"),
    ] {
        let told = asked.read(&input).unwrap_err();
        assert!(told.contains(says), "{input}: {told}");
        assert!(told.contains("- Status: one of: Open, Paid\n"), "{told}");
    }
}

#[test]
fn a_question_shows_few_rows_and_says_how_many() {
    let columns = invoices();
    let asked = Asked {
        columns: &columns,
        page: &shown,
    };
    for (input, rows, skip) in [
        (json!({}), 10, 0),
        (json!({ "rows": 0 }), 0, 0),
        (json!({ "rows": 500, "from_row": 26 }), 25, 25),
        (
            json!({ "from_row": 0, "count_by": "", "sort_by": null }),
            10,
            0,
        ),
    ] {
        let question = asked.read(&input).unwrap();
        assert_eq!((question.rows, question.skip), (rows, skip), "{input}");
        assert_eq!((question.count_by, question.sort), (None, None), "{input}");
    }
    let sorted = asked.read(&json!({ "sort_by": "due", "descending": true }));
    let sort = sorted.unwrap().sort.unwrap();
    assert_eq!(sort.direction, Direction::Descending);
    assert_eq!(sort.property, Some(columns[2].id.into()));
}

/// Every word that the tool offers goes with some kind of column.
#[test]
fn the_tool_offers_no_word_that_means_nothing() {
    let kinds: Vec<PropertyKind> = invoices().iter().map(|column| column.kind).collect();
    for (word, is) in Compares::WORDS {
        assert_eq!(Compares::read(word), Some(is));
        let goes = kinds.iter().any(|kind| is.on(*kind).is_some());
        assert!(goes, "{word}");
    }
}

#[test]
fn an_argument_that_is_none_is_refused_and_one_that_means_the_same_is_taken() {
    let columns = invoices();
    let asked = Asked {
        columns: &columns,
        page: &shown,
    };
    for (input, says) in [
        (json!({ "having": "x" }), "no `having`"),
        (json!({ "filter": [], "filters": [] }), "twice"),
        (
            json!({ "filters": [{ "column": "Status", "is": "is", "value": "Paid", "not": true }] }),
            "`column`, `is`, `values`",
        ),
        (
            json!({ "filters": ["Status = Paid"] }),
            "as an object with `column`",
        ),
        (json!({ "where": { "column": "Status" } }), "no filter"),
        (json!([1]), "as an object with `database`"),
    ] {
        let told = asked.read(&input).unwrap_err();
        assert!(told.contains(says), "{input}: {told}");
    }
    let one = json!({ "property": "Status", "op": "=", "value": "Paid" });
    let said =
        json!({ "page": 1, "where": one, "limit": 5, "group_by": "Status", "order_by": "Due" });
    let question = asked.read(&said).unwrap();
    assert_eq!((question.filters.len(), question.rows), (1, 5));
    assert!(question.count_by.is_some() && question.sort.is_some());
}
