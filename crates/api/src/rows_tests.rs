use serde_json::json;

use super::*;
use crate::PropertyId;

#[test]
fn a_test_is_written_as_it_is_read() {
    for test in [
        json!({ "property": "Status", "is": "any_of", "value": ["Doing"] }),
        json!({ "property": PropertyId::generate(), "is": "empty" }),
        json!({ "field": "title", "is": "contains", "value": "seed" }),
        json!({ "field": "created_at", "is": "within", "value": "today-7/today" }),
    ] {
        let read: RowTest = serde_json::from_value(test.clone()).unwrap();
        assert!(RowSubject::read(read.property.as_ref(), read.field).is_some());
        assert_eq!(serde_json::to_value(read).unwrap(), test);
    }
    let status = PropertyRef::try_from("Status".to_owned()).unwrap();
    assert_eq!(RowSubject::read(Some(&status), Some(RowField::Title)), None);
    assert_eq!(RowSubject::read(None, None), None);
}

#[test]
fn a_group_has_fifty_tests_at_most_and_none_in_it() {
    let test = json!({ "field": "title", "is": "filled" });
    let group = |tests: usize| json!({ "filters": vec![test.clone(); tests] });
    let read: FilterGroup = serde_json::from_value(group(50)).unwrap();
    assert_eq!((read.fits, read.filters.len()), (Fits::All, 50));
    let refused = serde_json::from_value::<FilterGroup>(group(51)).unwrap_err();
    assert!(refused.to_string().contains("at most 50"), "{refused}");
    let nested = json!({ "filters": [group(1)] });
    assert!(serde_json::from_value::<FilterGroup>(nested).is_err());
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
fn a_group_is_one_word() {
    let option = Uuid::now_v7();
    for (group, text) in [
        (RowGroup::None, "none".to_owned()),
        (RowGroup::Ticked, "true".to_owned()),
        (RowGroup::Unticked, "false".to_owned()),
        (RowGroup::Thing(option), option.to_string()),
    ] {
        let key = GroupKey::from(group);
        let value = match group {
            RowGroup::None => json!(""),
            RowGroup::Thing(id) => json!(id),
            RowGroup::Ticked => json!(true),
            RowGroup::Unticked => json!(false),
        };
        assert_eq!(serde_json::to_value(group.value()).unwrap(), value);
        assert_eq!(serde_json::to_value(key).unwrap(), json!(text));
        assert_eq!(
            serde_json::from_value::<GroupKey>(json!(text)).unwrap(),
            key
        );
    }
    assert!(serde_json::from_value::<GroupKey>(json!("Doing")).is_err());
}

#[test]
fn whoever_asks_for_rows_need_say_nothing() {
    let all: SearchRows = serde_json::from_value(json!({})).unwrap();
    assert_eq!(all, SearchRows::default());
    assert_eq!(all.days(), Ok(None));
    let wrong = json!({ "from": "2026-05-02", "to": "2026-05-01" });
    let wrong: SearchRows = serde_json::from_value(wrong).unwrap();
    assert_eq!(wrong.days().unwrap_err().field, "from");
    // What does nothing beside something else is said to nobody's harm, and refused all the same.
    let page = PageId(Uuid::now_v7());
    for (wrong, field) in [
        (json!({ "page_ids": [page], "after": "abc" }), "after"),
        (json!({ "page_ids": [page], "limit": 5 }), "limit"),
        (
            json!({ "from": "2026-05-01", "group_by": "Status" }),
            "from",
        ),
        (json!({ "to": "2026-05-01", "group": "none" }), "from"),
    ] {
        let asked: SearchRows = serde_json::from_value(wrong.clone()).unwrap();
        assert_eq!(asked.days().unwrap_err().field, field, "{wrong}");
    }
    let days = json!({ "from": "2026-05-01", "group_by": "" });
    let days: SearchRows = serde_json::from_value(days).unwrap();
    assert!(days.days().unwrap().is_some());
    for wrong in [json!({ "limit": 0 }), json!({ "limit": 1001 })] {
        assert!(serde_json::from_value::<SearchRows>(wrong).is_err());
    }
}
