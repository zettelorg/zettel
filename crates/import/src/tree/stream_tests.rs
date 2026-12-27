//! Entries that come out of each other, and what is no JSON.

use super::*;

type Seen = (usize, Option<usize>, String, Children);

fn all(json: &str) -> Result<Vec<Seen>, Broken> {
    let mut entries = Vec::new();
    let json = format!(r#"{{"formatVersion":2,"files":{json}}}"#);
    read(&mut json.as_bytes(), 100, &mut |entry| {
        entries.push((entry.number, entry.parent, entry.json, entry.children));
        Ok(Go::On)
    })?;
    entries.sort_by_key(|entry| entry.0);
    Ok(entries)
}

#[test]
fn entries_are_taken_out_of_each_other() {
    let json = r#" [ {"a": 1, "children": [ {"b": [1, {"c": " x "}]}, 7, {"children":[{}]} ], "d": "\"]"},
                     {"children": null}, {"children": 5}, {"children": []} ] "#;
    let entry = |number, parent, json: &str, children| (number, parent, json.to_owned(), children);
    assert_eq!(
        all(json).unwrap(),
        [
            entry(0, None, r#"{"a":1,"d":"\"]"}"#, Children::Some),
            entry(1, Some(0), r#"{"b":[1,{"c":" x "}]}"#, Children::None),
            entry(2, Some(0), "7", Children::None),
            entry(3, Some(0), "{}", Children::Some),
            entry(4, Some(3), "{}", Children::None),
            entry(5, None, "{}", Children::None),
            entry(6, None, "{}", Children::Malformed),
            entry(7, None, "{}", Children::None),
        ]
    );
}

/// It would be a hundred thousand calls.
#[test]
fn depth_costs_no_stack() {
    let depth = 100_000;
    let json = format!(
        r#"{{"files":[{}{}]}}"#,
        r#"{"children":["#.repeat(depth),
        "]}".repeat(depth)
    );
    let mut deepest = 0;
    let head = read(&mut json.as_bytes(), depth, &mut |entry| {
        deepest = deepest.max(entry.number);
        Ok(Go::On)
    });
    assert!(head.unwrap().has_files);
    assert_eq!(deepest, depth - 1);
}

#[test]
fn what_is_no_json_is_refused() {
    for json in [
        "[",
        "[{]",
        "[{}",
        "[{} {}]",
        "[{},]",
        r#"[{"a"}]"#,
        r#"[{"a":}]"#,
        r#"[{"a":1,}]"#,
        r#"[{a:1}]"#,
        r#"["]"#,
        "[{}]]",
        "[,]",
    ] {
        let read = all(json);
        let is_refused = matches!(read, Err(Broken::Meta(MetaError::InvalidJson { .. })));
        assert!(is_refused, "{json}: {read:?}");
    }
    let nested = format!("[{{\"a\":{}{}}}]", "[".repeat(65), "]".repeat(65));
    assert!(matches!(
        all(&nested),
        Err(Broken::Meta(MetaError::TooDeep { limit: 64 }))
    ));
    let many = format!("[{}{{}}]", "{},".repeat(100));
    let too_many = all(&many);
    assert!(matches!(
        too_many,
        Err(Broken::Meta(MetaError::TooManyNotes { limit: 100 }))
    ));
}

#[test]
fn it_can_be_stopped() {
    let mut seen = 0;
    let json = br#"{"files":[{},{},{},"#;
    let head = read(&mut &json[..], 100, &mut |_| {
        seen += 1;
        Ok(if seen == 2 { Go::Stop } else { Go::On })
    });
    assert!(head.is_ok());
    assert_eq!(seen, 2);
}
