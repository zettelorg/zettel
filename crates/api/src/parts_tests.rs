use serde_json::json;

use super::*;
use crate::{FileId, FileList, PageTree, Tag, TagList};

fn asked(query: serde_json::Value) -> serde_json::Result<PartOf<FileList>> {
    serde_json::from_value(query)
}

#[test]
fn a_part_that_nobody_describes_is_the_first_one() {
    let part = asked(json!({})).unwrap();
    assert_eq!((part.after, part.limit), (None, Limit::USUAL));
    assert_eq!(part.limit.get(), FileList::USUAL);
    assert_eq!(Limit::<PageTree>::default().get(), 300);

    let last = FileId::generate();
    let part = asked(json!({ "after": last, "limit": 7 })).unwrap();
    assert_eq!((part.after, part.limit.get()), (Some(last), 7));
}

/// One type is on the wire for all lists, and each list has its own bounds.
#[test]
fn a_list_gives_no_more_than_it_says() {
    for count in [1, 500] {
        assert!(asked(json!({ "limit": count })).is_ok(), "{count}");
    }
    let refused = |count: i32| {
        let wrong = asked(json!({ "limit": count })).unwrap_err();
        wrong.to_string()
    };
    for count in [0, 501, 5001] {
        assert_eq!(refused(count), "the limit of this list must be 1 to 500");
    }
    assert!(!refused(-1).is_empty());
    let most = ListLimit::try_from(500).ok();
    assert_eq!(Limit::<PageTree>::read(most), Ok(Limit::MOST));
}

#[test]
fn the_document_has_the_numbers_of_each_list() {
    let parameters = PartOf::<PageTree>::into_params(|| None);
    let parameters = serde_json::to_value(parameters).unwrap();
    let said = |at: usize| {
        (
            parameters[at]["name"].clone(),
            parameters[at]["schema"].clone(),
        )
    };
    let named = |name: &str| json!({ "$ref": format!("#/components/schemas/{name}") });
    assert_eq!(said(0), (json!("after"), named("TreeCursor")));
    // Of all lists the longest part has 5,000 items, and this one says its own number.
    let limit = json!({ "allOf": [named("ListLimit"), { "type": "integer", "maximum": 500 }] });
    assert_eq!(said(1), (json!("limit"), limit));
    let limit = "How many items at most, 1 to 500; 300 if it is left out";
    assert_eq!(parameters[1]["description"], limit);
    assert_eq!(parameters[1]["required"], false);
}

/// A program that reads a list to its end stops there, and needs to know nothing of which lists have parts.
#[test]
fn a_whole_list_says_that_nothing_follows() {
    let none: TagList = Vec::<Tag>::new().into();
    let json = json!({ "items": [], "next": null });
    assert_eq!(serde_json::to_value(&none).unwrap(), json);
    assert_eq!(serde_json::from_value::<TagList>(json).unwrap(), none);
    let more = json!({ "items": [], "next": "x" });
    assert!(serde_json::from_value::<TagList>(more).is_err());
    assert_eq!(NoNext::decl(&ts_rs::Config::new()), "type NoNext = null;");
}
