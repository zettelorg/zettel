use std::collections::BTreeSet;

use serde_json::json;

use super::*;

/// Every way to give or leave out each of the five fields: there are 48.
fn all_said() -> Vec<SaidPlace> {
    let page = [None, Some(PageId::generate())];
    let space = [None, Some(SpaceId::generate())];
    let mut all = Vec::new();
    for parent_page_id in page {
        for space_id in space {
            for before_page_id in page {
                for after_page_id in page {
                    for position in [None, Some(ListEnd::First), Some(ListEnd::Last)] {
                        all.push(SaidPlace {
                            parent_page_id,
                            space_id,
                            before_page_id,
                            after_page_id,
                            position,
                        });
                    }
                }
            }
        }
    }
    all
}

/// What is said is one place, or nothing, or the field that is wrong. A place that was read is written so that it is
/// read as the same one, and no two different things that were said are the same place but for a `last` that was left
/// out.
#[test]
fn whatever_is_said_is_one_place_or_one_wrong_field() {
    let all = all_said();
    assert_eq!(all.len(), 48);
    let mut wrong = BTreeSet::new();
    let mut places = Vec::new();
    for said in all {
        let is_within = said.parent_page_id.is_some() || said.space_id.is_some();
        let is_beside = said.before_page_id.is_some() || said.after_page_id.is_some();
        let is_too_much = (said.parent_page_id.is_some() && said.space_id.is_some())
            || (said.before_page_id.is_some() && said.after_page_id.is_some());
        let is_misplaced = said.position.is_some() && (is_beside || !is_within);
        match said.read() {
            Ok(None) => assert_eq!(said, SaidPlace::default()),
            Ok(Some(place)) => {
                assert!(!is_too_much && !is_misplaced, "{said:?}");
                let is_in = matches!(place, NewPlace::In { .. });
                assert_eq!(is_in, !is_beside, "{said:?}");
                assert_eq!(SaidPlace::from(place).read(), Ok(Some(place)));
                assert_eq!(said.read_one(), Ok(place));
                places.push(place);
            }
            Err(WrongField { field, message }) => {
                assert!(is_too_much || is_misplaced, "{said:?}: {message}");
                // It is one that was sent, and the words say what else to do.
                let sent = json!({
                    "parent_page_id": said.parent_page_id,
                    "space_id": said.space_id,
                    "before_page_id": said.before_page_id,
                    "after_page_id": said.after_page_id,
                    "position": said.position,
                });
                assert!(!sent[field].is_null(), "{said:?}: {field}");
                assert!(
                    message.contains("`parent_page_id`") || message.contains("`before_page_id`")
                );
                assert_eq!(said.read_one(), Err(WrongField { field, message }));
                wrong.insert(field);
            }
        }
    }
    // `first`, `last` and nothing in each of a page and a space, and the two sides of a page that has to be in one of
    // those, or anywhere.
    assert_eq!(places.len(), 12);
    let fields = ["after_page_id", "position", "space_id"];
    assert_eq!(wrong, BTreeSet::from(fields));
}

#[test]
fn a_move_says_where_in_plain_fields() {
    let (page_id, space_id) = (PageId::generate(), SpaceId::generate());
    let read = |body: serde_json::Value| {
        PageMove::try_from(serde_json::from_value::<MovePage>(body).unwrap())
    };
    for (body, place) in [
        (
            json!({ "parent_page_id": page_id }),
            NewPlace::last_in(ParentRef::Page { page_id }),
        ),
        // Many programs send what they leave out as `null`.
        (
            json!({
                "space_id": space_id, "position": "first", "parent_page_id": null, "before_page_id": null,
                "after_page_id": null, "access_change": null,
            }),
            NewPlace::first_in(ParentRef::Space { space_id }),
        ),
        (
            json!({ "before_page_id": page_id }),
            NewPlace::before(page_id),
        ),
        (
            json!({ "before_page_id": page_id, "space_id": space_id }),
            NewPlace::NextTo {
                page_id,
                side: Side::Before,
                within: Some(ParentRef::Space { space_id }),
            },
        ),
    ] {
        let access_change = AccessChangeConsent::Accept;
        let wanted = PageMove {
            place,
            access_change,
        };
        assert_eq!(read(body), Ok(wanted));
        assert_eq!(PageMove::try_from(MovePage::from(wanted)), Ok(wanted));
    }
    let ask = read(json!({ "after_page_id": page_id, "access_change": "ask" })).unwrap();
    assert_eq!(ask.access_change, AccessChangeConsent::Ask);
    // What a program of ours leaves out is not sent.
    let sent = serde_json::to_value(MovePage::from(ask)).unwrap();
    assert_eq!(
        sent,
        json!({ "after_page_id": page_id, "access_change": "ask" })
    );
    assert_eq!(read(json!({})).unwrap_err().field, "parent_page_id");
}

#[test]
fn a_page_goes_back_to_where_it_was_unless_something_else_is_said() {
    let read = |body: serde_json::Value| {
        PageRestore::try_from(serde_json::from_value::<MovePage>(body).unwrap())
    };
    for nothing in [
        json!({}),
        json!({ "space_id": null }),
        json!({ "access_change": "ask" }),
    ] {
        assert_eq!(read(nothing), Ok(PageRestore::Original));
    }
    let page_id = PageId::generate();
    let into = PageRestore::Into(PageMove {
        place: NewPlace::last_in(ParentRef::Page { page_id }),
        access_change: AccessChangeConsent::Accept,
    });
    assert_eq!(read(json!({ "parent_page_id": page_id })), Ok(into));
    for to in [into, PageRestore::Original] {
        assert_eq!(PageRestore::try_from(MovePage::from(to)), Ok(to));
    }
    // Whoever says a position means another place, and has to name it.
    let wrong = read(json!({ "position": "first" })).unwrap_err();
    assert_eq!(wrong.field, "position");
}

/// What an answer says about before is a move that brings the page back, and says where that has to be.
#[test]
fn where_a_page_was_is_sent_back_as_it_is() {
    let (page_id, sibling) = (PageId::generate(), PageId::generate());
    let space_id = SpaceId::generate();
    for parent in [ParentRef::Page { page_id }, ParentRef::Space { space_id }] {
        for (after, place) in [
            (None, NewPlace::first_in(parent)),
            (
                Some(sibling),
                NewPlace::NextTo {
                    page_id: sibling,
                    side: Side::After,
                    within: Some(parent),
                },
            ),
        ] {
            let was = PlaceWas::from(OldPlace { parent, after });
            let sent = serde_json::to_value(was).unwrap();
            let to = serde_json::from_value::<MovePage>(sent).unwrap();
            assert_eq!(PageMove::try_from(to).unwrap().place, place);
        }
    }
}
