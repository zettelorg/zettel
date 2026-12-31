use serde_json::json;

use super::*;
use crate::Limit;

#[test]
fn a_place_in_the_results_is_a_rank_a_moment_and_a_page() {
    let page_id = PageId::generate();
    let id = page_id.0.simple();
    let best = |certainty, score| SearchRank::Best { certainty, score };
    for (rank, text) in [
        (best(SearchCertainty::Complete, 1.5), "003ff8000000000000"),
        (best(SearchCertainty::Guessed, -2.0), "01c000000000000000"),
        (SearchRank::Date { at: 258 }, "020000000000000102"),
        (SearchRank::Date { at: -1 }, "02ffffffffffffffff"),
    ] {
        let place = SearchPlace {
            as_of: 17,
            rank,
            page_id,
        };
        let cursor = SearchCursor::from(place);
        assert_eq!(cursor.read(), Some(place));
        let written = serde_json::to_value(cursor).unwrap();
        assert_eq!(written, json!(format!("{text}0000000000000011{id}")));
        let read = serde_json::from_value::<SearchCursor>(written);
        assert_eq!(read.unwrap(), cursor);
    }
    for bad in ["", "003ff8000000000000", "next"] {
        assert!(serde_json::from_value::<SearchCursor>(json!(bad)).is_err());
    }
    // Another kind, and no number.
    for made_up in ["03", "007ff8", "01fff0"] {
        let text = format!("{made_up:0<66}");
        let read = serde_json::from_value::<SearchCursor>(json!(text));
        assert_eq!(read.unwrap().read(), None, "{text}");
    }
}

#[test]
fn a_list_of_a_search_names_a_bounded_number_of_things() {
    let id = PageId::generate().0;
    for (field, one) in [
        ("below_page_ids", json!(id)),
        ("space_ids", json!(id)),
        ("tag_ids", json!(id)),
        ("tags", json!("Soup")),
        ("created_by_ids", json!(id)),
    ] {
        for (count, is_fine) in [(0, true), (20, true), (21, false)] {
            let search = json!({ field: vec![one.clone(); count] });
            let read = serde_json::from_value::<SearchRequest>(search);
            assert_eq!(read.is_ok(), is_fine, "{field} {count}: {read:?}");
        }
    }
}

#[test]
fn nothing_of_a_search_is_needed() {
    let read: SearchRequest = serde_json::from_value(json!({})).unwrap();
    assert_eq!(read, SearchRequest::default());
    let null = json!({
        "text": null, "typing": null, "below_page_ids": null, "space_ids": null, "tag_ids": null, "tags": null,
        "created_by_ids": null, "edited_from": null, "edited_to": null, "created_from": null, "created_to": null,
        "title_only": null, "sort": null, "after": null, "limit": null,
    });
    assert_eq!(serde_json::from_value::<SearchRequest>(null).unwrap(), read);
}

#[test]
fn either_day_can_stand_alone_and_they_are_in_order() {
    let day = |text: &str| serde_json::from_value::<Day>(json!(text)).unwrap();
    let (first, last) = (day("2026-01-01"), day("2026-12-31"));
    for (from, to, is_fine) in [
        (Some(first), None, true),
        (None, Some(last), true),
        (Some(first), Some(last), true),
        (Some(first), Some(first), true),
        (Some(last), Some(first), false),
    ] {
        let edited = SearchRequest {
            edited_from: from,
            edited_to: to,
            ..SearchRequest::default()
        };
        let created = SearchRequest {
            created_from: from,
            created_to: to,
            ..SearchRequest::default()
        };
        for (read, field) in [
            (edited.edited(), "edited_from"),
            (created.created(), "created_from"),
        ] {
            match read {
                Ok(span) => {
                    let span = span.unwrap();
                    assert_eq!((span.from(), span.to(), true), (from, to, is_fine));
                }
                Err(wrong) => assert_eq!((wrong.field, false), (field, is_fine)),
            }
        }
        assert_eq!(edited.created(), Ok(None));
    }
}

#[test]
fn a_search_answers_with_1_to_20_pages() {
    for (limit, is_fine) in [(0, false), (1, true), (20, true), (21, false)] {
        let search = json!({ "text": "soup", "limit": limit });
        let read = serde_json::from_value::<SearchRequest>(search);
        let limit_of = |read: SearchRequest| Limit::<SearchResponse>::read(read.limit).ok();
        let limited = read.ok().and_then(limit_of).map(Limit::get);
        assert_eq!(limited, is_fine.then_some(limit), "{limit}");
    }
}

/// Whether a word is whole can be seen at its end, so nothing is trimmed.
#[test]
fn the_text_is_kept_as_it_was_typed() {
    let read = |text: &str| SearchText::try_from(text.to_owned()).map(String::from);
    for kept in ["", "soup ", " \"pea soup\" -ham", &"é".repeat(500)] {
        assert_eq!(read(kept).as_deref(), Ok(kept));
    }
    for refused in ["a\nb", "a\0", "\u{202e}", &"é".repeat(501)] {
        assert!(read(refused).is_err(), "{refused:?}");
    }
}
