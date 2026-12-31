use super::*;

#[test]
fn a_number_is_read_however_a_model_writes_it() {
    for (value, expected) in [
        (json!(3), Some(3)),
        (json!("3"), Some(3)),
        (json!("s3"), Some(3)),
        (json!("[[s12]]"), Some(12)),
        (json!(-1), None),
        (json!(u64::MAX), None),
        (json!("Rent"), None),
        (json!("1 and 2"), None),
        (json!("Kitchen 2"), None),
        (json!("+3"), None),
        (json!("[[s3"), None),
        (json!(" [[3]] "), Some(3)),
        (json!(null), None),
        (json!([3]), None),
    ] {
        assert_eq!(number(&value), expected, "{value}");
    }
}

#[test]
fn a_text_that_is_too_long_says_so_and_is_cut_between_characters() {
    assert_eq!(cut("short".to_owned(), 5), "short");
    assert_eq!(
        cut("éééé".to_owned(), 5),
        "éé\n(Cut here: there is no room for more.)"
    );
}

#[test]
fn every_tool_takes_an_object_and_says_what_each_argument_is() {
    for tool in tools() {
        assert_eq!(tool.input["type"], "object", "{}", tool.name);
        let required = tool.input["required"].as_array().unwrap();
        let properties = tool.input["properties"].as_object().unwrap();
        for (name, property) in properties {
            assert!(property["description"].is_string(), "{} {name}", tool.name);
        }
        let known = |name: &Value| properties.contains_key(name.as_str().unwrap());
        assert!(required.iter().all(known), "{}", tool.name);
    }
}

#[test]
fn what_is_said_of_a_page_names_its_space_and_no_page_above_it() {
    let path = [
        PathStep::Space {
            name: "Home".to_owned().try_into().unwrap(),
        },
        PathStep::Page {
            title: "Contracts".to_owned().try_into().unwrap(),
        },
        PathStep::Hidden,
    ];
    let at = Timestamp::from(time::OffsetDateTime::UNIX_EPOCH);
    assert_eq!(
        about("Rent", &path, at),
        "Rent\nSpace: Home. Edited: 1970-01-01\n"
    );
    assert_eq!(
        about("", &[], at),
        "(without a title)\nEdited: 1970-01-01\n"
    );
}

#[test]
fn the_words_of_a_link_begin_where_nobody_has_written_a_bracket() {
    for (text, words) in [
        ("See [Rent]", Some("[Rent]")),
        (r"See [Rent \[2026\]]", Some(r"[Rent \[2026\]]")),
        (r"a \\[Rent]", Some("[Rent]")),
        ("[One] and [Two]", Some("[Two]")),
        (r"none \[", None),
        ("", None),
    ] {
        assert_eq!(opening(text).map(|at| &text[at..]), words, "{text}");
    }
}

#[test]
fn a_page_that_was_found_says_under_which_heading_and_what_it_lacks() {
    let id = "00000000-0000-7000-8000-000000000001";
    let hit = |reason: Value, heading: Value| -> SearchHit {
        let hit = json!({
            "id": id, "title": "Pea soup", "kind": "page",
            "parent_page_id": null, "space_id": id, "in_space_id": id, "detached": false, "sort_key": "a0",
            "other_names": [], "icon": null, "level": "edit", "updated_at": "2026-12-25T15:04:05Z",
            "edited_by": null, "is_public": false, "title_parts": [], "found_as": null,
            "path": [{ "step": "space", "name": "Family" }],
            "snippet": {
                "parts": [{ "text": "a hot  soup", "emphasis": "plain" }],
                "start": "cut", "end": "whole", "heading": heading,
            },
            "reason": reason, "certainty": "guessed", "coverage": "whole",
            "found_in": ["text"], "words": 120, "url": "https://notes.example.org/p/1",
        });
        serde_json::from_value(hit).unwrap()
    };
    let lacks = hit(
        json!({ "why": "without", "words": ["cold"] }),
        json!("Winter"),
    );
    assert_eq!(
        about_hit(&lacks),
        "Pea soup\nSpace: Family. Edited: 2026-12-25\nNot on this page: cold\nUnder the heading: Winter\n… a hot soup …\n\n"
    );
    let whole = hit(json!({ "why": "as_typed" }), Value::Null);
    assert_eq!(
        about_hit(&whole),
        "Pea soup\nSpace: Family. Edited: 2026-12-25\n… a hot soup …\n\n"
    );
}
