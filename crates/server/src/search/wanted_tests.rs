use serde_json::{Value, json};
use zettel_api::{SearchCertainty, SpaceId, TagId, UserId};

use super::*;

const NOW: i64 = 1_798_243_200 + 3_600; // 2026-12-26, one hour after midnight

fn read(json: Value) -> Result<Wanted, AppError> {
    called(json, Called::default())
}

fn called(json: Value, called: Called) -> Result<Wanted, AppError> {
    let mut whole = json!({ "text": "soup" });
    let fields = json.as_object().unwrap().clone();
    whole.as_object_mut().unwrap().extend(fields);
    let request = serde_json::from_value(whole).unwrap();
    Wanted::read(
        request,
        called,
        OffsetDateTime::from_unix_timestamp(NOW).unwrap(),
    )
}

#[test]
fn a_range_has_its_first_and_its_last_day() {
    for (days, expected) in [
        (
            json!({ "edited_from": "2026-01-01", "edited_to": "2026-01-01" }),
            "2026-01-01 2026-01-02",
        ),
        (
            json!({ "edited_from": "2026-12-20" }),
            "2026-12-20 9999-12-31",
        ),
        (
            json!({ "edited_to": "2026-12-20" }),
            "0000-01-01 2026-12-21",
        ),
        (
            json!({ "edited_from": "9999-12-31", "edited_to": "9999-12-31" }),
            "9999-12-31 9999-12-31",
        ),
    ] {
        let wanted = read(days.clone()).unwrap();
        let [range] = wanted.filters.edited.as_slice() else {
            panic!("{days}: {wanted:?}");
        };
        let found = format!("{} {}", range.start.date(), range.end.date());
        assert_eq!(found, expected, "{days}");
        assert!(wanted.filters.created.is_empty(), "{days}");
    }
    let backwards = json!({ "created_from": "2026-01-02", "created_to": "2026-01-01" });
    let refused = read(backwards).unwrap_err();
    assert!(
        matches!(&refused, AppError::BadRequest { field, .. } if field == "created_from"),
        "{refused:?}"
    );
}

#[test]
fn a_tag_by_its_name_is_as_good_as_by_its_id() {
    let [by_id, by_name] = [(); 2].map(|()| TagId::generate());
    let named = Called {
        tags: vec![by_name],
        ..Called::default()
    };
    let wanted = called(json!({ "tag_ids": [by_id] }), named).unwrap();
    assert_eq!(wanted.filters.tags, [by_id, by_name]);
}

#[test]
fn a_person_by_their_name_is_as_good_as_by_their_id() {
    let [by_id, by_name] = [(); 2].map(|()| UserId::generate());
    let named = Called {
        people: vec![by_name],
        ..Called::default()
    };
    let wanted = called(json!({ "created_by_ids": [by_id] }), named).unwrap();
    assert_eq!(wanted.filters.authors, [by_id, by_name]);
}

/// And one of somebody who still types asks for none either.
#[test]
fn a_search_that_is_limited_to_something_asks_for_no_spaces() {
    let asks = |json: Value| read(json).unwrap().asks_for_spaces();
    assert!(asks(json!({})));
    assert!(asks(
        json!({ "title_only": true, "limit": 1, "sort": "edited_newest" })
    ));
    let after = SearchCursor::from(SearchPlace {
        as_of: NOW,
        rank: SearchRank::Best {
            certainty: SearchCertainty::Complete,
            score: 1.0,
        },
        page_id: PageId::generate(),
    });
    for limited in [
        json!({ "typing": "in_progress" }),
        json!({ "text": " " }),
        json!({ "after": after }),
        json!({ "space_ids": [SpaceId::generate()] }),
        json!({ "tag_ids": [TagId::generate()] }),
        json!({ "created_from": "2026-01-01" }),
    ] {
        assert!(!asks(limited.clone()), "{limited}");
    }
}

#[test]
fn nothing_to_look_for_means_the_newest() {
    for (text, sort, order) in [
        ("soup", "best", By::Rank),
        (" ", "best", By::Date(Order::EditedNewest)),
        ("", "created_oldest", By::Date(Order::CreatedOldest)),
        ("soup", "created_newest", By::Date(Order::CreatedNewest)),
        ("soup", "edited_oldest", By::Date(Order::EditedOldest)),
    ] {
        let wanted = read(json!({ "text": text, "sort": sort })).unwrap();
        assert_eq!(wanted.order, order, "{text:?} {sort}");
        assert_eq!(wanted.has_text(), text == "soup");
    }
}

#[test]
fn a_cursor_goes_with_its_order() {
    let page = PageId::generate();
    let (score, certainty) = (1.5, SearchCertainty::Guessed);
    let ranks = [
        ("best", SearchRank::Best { certainty, score }),
        ("edited_newest", SearchRank::Date { at: 7 }),
    ];
    for (sort, _) in ranks {
        for (made_by, rank) in ranks {
            let place = SearchPlace {
                as_of: 86_400,
                rank,
                page_id: page,
            };
            let after = SearchCursor::from(place);
            let wanted = read(json!({ "sort": sort, "after": after }));
            match wanted {
                Ok(wanted) => {
                    assert_eq!((wanted.after, sort), (Some((rank, page)), made_by));
                    assert_eq!(wanted.now.unix_timestamp(), 86_400, "of the first part");
                }
                Err(error) => {
                    assert_ne!(sort, made_by);
                    assert!(matches!(error, AppError::BadRequest { .. }), "{error:?}");
                }
            }
        }
    }
}

#[test]
fn a_filter_by_what_is_below_a_page_stays_one_if_nothing_is() {
    let below = json!({ "below_page_ids": [PageId::generate()] });
    let wanted = read(below).unwrap();
    assert_eq!(wanted.for_index(Vec::new()).among, Some(Vec::new()));
    let space = SpaceId::generate();
    let others = json!({ "space_ids": [space], "title_only": true });
    let filters = read(others).unwrap().for_index(Vec::new());
    assert_eq!((filters.among, filters.look_in), (None, LookIn::Titles));
    assert_eq!(filters.spaces, [space]);
}
