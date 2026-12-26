use serde_json::{Value, json};
use zettel_api::{SearchCertainty, SpaceId};

use super::*;

const NOW: i64 = 1_798_243_200 + 3_600; // 2026-12-26, one hour after midnight

fn read(json: Value) -> Result<Wanted, AppError> {
    let mut whole = json!({ "text": "soup", "typing": "complete", "filters": [], "sort": "best", "after": null });
    let fields = json.as_object().unwrap().clone();
    whole.as_object_mut().unwrap().extend(fields);
    let request = serde_json::from_value(whole).unwrap();
    Wanted::read(request, OffsetDateTime::from_unix_timestamp(NOW).unwrap())
}

fn edited(within: Value) -> String {
    let wanted = read(json!({ "filters": [{ "filter": "edited", "within": within }] })).unwrap();
    let range = wanted.filters.edited.first().unwrap();
    format!("{} {}", range.start.date(), range.end.date())
}

#[test]
fn a_range_has_its_first_and_its_last_day() {
    for (within, expected) in [
        (json!({ "range": "today" }), "2026-12-26 2026-12-27"),
        (
            json!({ "range": "last_days", "days": 1 }),
            "2026-12-26 2026-12-27",
        ),
        (
            json!({ "range": "last_days", "days": 7 }),
            "2026-12-20 2026-12-27",
        ),
        // No day at all.
        (
            json!({ "range": "last_days", "days": 0 }),
            "2026-12-27 2026-12-27",
        ),
        (
            json!({ "range": "last_days", "days": u32::MAX }),
            "-9999-01-01 2026-12-27",
        ),
        (
            json!({ "range": "between", "from": "2026-01-01", "to": "2026-01-01" }),
            "2026-01-01 2026-01-02",
        ),
        (
            json!({ "range": "between", "from": "9999-12-31", "to": "9999-12-31" }),
            "9999-12-31 9999-12-31",
        ),
    ] {
        assert_eq!(edited(within.clone()), expected, "{within}");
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
    let below = json!([{ "filter": "below", "page_id": PageId::generate() }]);
    let wanted = read(json!({ "filters": below })).unwrap();
    assert_eq!(wanted.for_index(Vec::new()).among, Some(Vec::new()));
    let space = SpaceId::generate();
    let others = json!([{ "filter": "space", "space_id": space }, { "filter": "title_only" }]);
    let filters = read(json!({ "filters": others }))
        .unwrap()
        .for_index(Vec::new());
    assert_eq!((filters.among, filters.look_in), (None, LookIn::Titles));
    assert_eq!(filters.spaces, [space]);
}
