use serde_json::{Value, json};

use super::*;

fn filter_of(parts: Value) -> Value {
    json!({ "hold": "all", "parts": parts })
}

#[test]
fn every_test_is_written_as_it_is_read() {
    let property = PropertyId::generate();
    let (option, tag, page) = (OptionId::generate(), TagId::generate(), PageId::generate());
    let me = json!({ "person": "me" });
    let today = json!({ "day": "from_today", "days": 0 });
    let tests = [
        json!({ "test": "title", "title": { "is": "contains", "text": "seed" } }),
        json!({ "test": "text", "property_id": property, "text": { "is": "empty" } }),
        json!({ "test": "number", "property_id": property, "number": { "is": "at_least", "number": 2.5 } }),
        json!({ "test": "checkbox", "property_id": property, "tick": "unticked" }),
        json!({ "test": "days", "property_id": property, "days": { "is": "before", "day": today } }),
        json!({ "test": "option", "property_id": property, "options": { "is": "any_of", "of": [option] } }),
        json!({ "test": "tag", "tags": { "is": "none_of", "of": [tag] } }),
        json!({ "test": "person", "property_id": property, "people": { "is": "any_of", "of": [me] } }),
        json!({ "test": "page", "property_id": property, "pages": { "is": "none_of", "of": [page] } }),
        json!({ "test": "created", "within": { "range": "today" } }),
        json!({ "test": "edited", "within": { "range": "today" } }),
        json!({ "test": "created_by", "people": { "is": "filled" } }),
    ];
    let mut kinds = std::collections::BTreeSet::new();
    for test in tests {
        let read: RowTest = serde_json::from_value(test.clone()).unwrap();
        kinds.insert(nth(&read));
        assert_eq!(serde_json::to_value(read).unwrap(), test);
    }
    assert_eq!(kinds.len(), KINDS, "a kind of test is not in the list");
}

/// How many kinds of test there are. A new one does not compile here until it has its number, and then it is
/// missing from the list above.
const KINDS: usize = 12;

fn nth(test: &RowTest) -> usize {
    match test {
        RowTest::Title { .. } => 1,
        RowTest::Text { .. } => 2,
        RowTest::Number { .. } => 3,
        RowTest::Checkbox { .. } => 4,
        RowTest::Days { .. } => 5,
        RowTest::Option { .. } => 6,
        RowTest::Tag { .. } => 7,
        RowTest::Person { .. } => 8,
        RowTest::Page { .. } => 9,
        RowTest::Created { .. } => 10,
        RowTest::Edited { .. } => 11,
        RowTest::CreatedBy { .. } => KINDS,
    }
}

#[test]
fn a_filter_has_two_levels_and_fifty_tests() {
    let test = json!({ "test": "created", "within": { "range": "today" } });
    let group = |tests: usize| json!({ "part": "group", "hold": "any", "tests": vec![test.clone(); tests] });
    let single = json!({ "part": "test", "test": test });
    let fits = filter_of(json!([group(25), group(24), single]));
    assert!(serde_json::from_value::<RowFilter>(fits).is_ok());
    for too_many in [json!([group(25), group(25), single]), json!([group(51)])] {
        let refused = serde_json::from_value::<RowFilter>(filter_of(too_many)).unwrap_err();
        assert!(
            refused.to_string().contains("at most 50 tests"),
            "{refused}"
        );
    }
    // A group in a group is not a test.
    let nested = filter_of(json!([{ "part": "group", "hold": "any", "tests": [group(1)] }]));
    assert!(serde_json::from_value::<RowFilter>(nested).is_err());
    assert_eq!(
        serde_json::to_value(RowFilter::none()).unwrap(),
        filter_of(json!([]))
    );
}

#[test]
fn a_place_is_made_of_letters_that_need_no_escaping() {
    assert!(RowPlace::try_from("Zm9v-YmFy_0".to_owned()).is_ok());
    for wrong in ["", "a b", "a/b", "a=", "ä"] {
        assert!(RowPlace::try_from(wrong.to_owned()).is_err(), "{wrong:?}");
    }
    assert!(RowPlace::try_from("a".repeat(2001)).is_err());
}

#[test]
fn whoever_asks_for_rows_says_little() {
    let asked = json!({ "by": { "by": "first_view" }, "wanted": { "wanted": "first" } });
    let read: RowsRequest = serde_json::from_value(asked).unwrap();
    assert_eq!(read.today, Today::Utc);
    let many: Vec<_> = (0..=MAX_AMONG).map(|_| PageId::generate()).collect();
    let only = json!({ "wanted": "only", "page_ids": many });
    assert!(serde_json::from_value::<RowsWanted>(only).is_err());
}

#[test]
fn some_rows_change_together_and_not_none() {
    let change = json!({
        "page_id": PageId::generate(),
        "change": { "property_id": PropertyId::generate(), "edit": { "edit": "clear" } },
    });
    let of = |changes: usize| json!({ "changes": vec![change.clone(); changes] });
    assert!(serde_json::from_value::<RowsChange>(of(100)).is_ok());
    for wrong in [0, 101] {
        let refused = serde_json::from_value::<RowsChange>(of(wrong)).unwrap_err();
        assert!(
            refused.to_string().contains("1 to 100 changes"),
            "{refused}"
        );
    }
}

/// A flag of `ztl` cannot say "none of them", so whatever list may be empty may be left out.
#[test]
fn a_list_that_may_be_empty_may_be_left_out() {
    let row = json!({ "title": "Order seeds", "order": { "to": "last" } });
    let row: NewRow = serde_json::from_value(row).unwrap();
    assert!(row.values.is_empty());
    // Many programs send what they leave out as `null`.
    let null = json!({ "title": "Order seeds", "order": { "to": "last" }, "values": null });
    assert_eq!(serde_json::from_value::<NewRow>(null).unwrap(), row);
    let dragged: RowMove = serde_json::from_value(json!({ "order": { "order": "keep" } })).unwrap();
    assert!(dragged.values.is_empty());
    let added = json!({ "edit": "change_options", "add": [OptionId::generate()] });
    let added: crate::ValueEdit = serde_json::from_value(added).unwrap();
    assert!(matches!(added, crate::ValueEdit::ChangeOptions { remove, .. } if remove.is_empty()));
    let filter: RowFilter = serde_json::from_value(json!({ "hold": "all" })).unwrap();
    assert_eq!(filter, RowFilter::none());
    let table = json!({ "layout": "table", "group": { "group": "none" } });
    let plain = json!({ "layout": table, "filter": { "hold": "all" } });
    let plain: ViewSetup = serde_json::from_value(plain).unwrap();
    assert_eq!(plain, ViewSetup::table());
    // One that needs something is still refused without it.
    assert!(serde_json::from_value::<RowsChange>(json!({})).is_err());
}
