use std::collections::BTreeSet;
use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use utoipa::PartialSchema as _;

use super::*;

const GOLDEN: &str = include_str!("blocks_golden.json");

fn is_read<T: DeserializeOwned>(json: Value) -> bool {
    serde_json::from_value::<T>(json).is_ok()
}

#[test]
fn every_kind_of_block_has_the_published_json() {
    let golden: Value = serde_json::from_str(GOLDEN).unwrap();
    let blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(serde_json::to_value(&blocks).unwrap(), golden);

    let types = |of: &Value| of["content"]["type"].as_str().map(str::to_owned);
    let golden: BTreeSet<_> = golden
        .as_array()
        .unwrap()
        .iter()
        .filter_map(types)
        .collect();
    let schema = serde_json::to_string(&BlockContent::schema()).unwrap();
    for kind in &golden {
        assert!(
            schema.contains(&format!("[\"{kind}\"]")),
            "{kind}: {schema}"
        );
    }
    let declared = schema.matches(r#""enum":["#).count();
    assert_eq!(golden.len(), declared, "a kind without an example");
}

#[test]
fn a_field_is_never_left_out() {
    let whole = json!({ "id": null, "indent": 0, "content": { "type": "divider" } });
    assert!(is_read::<Block>(whole.clone()));
    // `Option` fields are the exception serde makes: `null` and nothing are the same.
    for field in ["indent", "content"] {
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(field);
        assert!(!is_read::<Block>(without), "{field}");
    }
    assert!(!is_read::<BlockContent>(json!({ "type": "paragraph" })));
    assert!(!is_read::<BlockContent>(
        json!({ "type": "canvas", "text": [] })
    ));
}

fn assert_limits<T, N>(min: N, max: N)
where
    T: DeserializeOwned + Debug + utoipa::PartialSchema + Into<N>,
    N: Copy + Debug + PartialEq + serde::Serialize + Into<i32>,
{
    for good in [min, max] {
        let read: T = serde_json::from_value(json!(good)).unwrap();
        assert_eq!(read.into(), good);
    }
    for bad in [
        json!(min.into() - 1),
        json!(max.into() + 1),
        json!("1"),
        json!(1.5),
    ] {
        assert!(!is_read::<T>(bad.clone()), "{bad}");
    }
    let schema = serde_json::to_value(T::schema()).unwrap();
    assert_eq!(schema["type"], "integer", "{schema}");
    assert_eq!(schema["minimum"], json!(min), "{schema}");
    assert_eq!(schema["maximum"], json!(max), "{schema}");
    assert!(schema["format"].is_string(), "{schema}");
}

#[test]
fn numbers_keep_their_limits() {
    assert_limits::<Indent, u8>(0, 32);
    assert_limits::<ImageWidth, u8>(10, 100);
    assert_limits::<HtmlHeight, u16>(40, 2000);
    assert_limits::<CellSpan, u8>(1, 100);
    let error = CellSpan::try_from(0).unwrap_err();
    assert_eq!(error.to_string(), "the span of a cell must be 1 to 100");
}

fn assert_text<T: DeserializeOwned>(good: &[&str], bad: &[&str]) {
    for text in good {
        assert!(is_read::<T>(json!(text)), "{text:?}");
    }
    for text in bad {
        assert!(!is_read::<T>(json!(text)), "{text:?}");
    }
}

#[test]
fn ids_and_languages_keep_their_limits() {
    let longest = "a".repeat(200);
    let too_long = "a".repeat(201);
    // The last is a copy that an editor made when two changes could not be merged.
    let good = ["a", "k3j9x0a7b2c1", &longest, "k3j9x0a7b2c1.1234567-89"];
    let bad = ["", &too_long, "a b", "é", "a/b", "a\0", "<a>"];
    assert_text::<BlockId>(&good, &bad);
    // A thread is a row of the database, and its id is a UUID like that of a page.
    let thread = "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1";
    assert_text::<ThreadId>(&[thread], &good);
    assert_text::<ThreadId>(&[], &bad);

    let longest = "a".repeat(40);
    let too_long = "a".repeat(41);
    assert_text::<CodeLanguage>(
        &["c", "c++", "c#", "objective-c", "asp.net", "f90", &longest],
        &["", &too_long, "a b", "é", "rust,ignore", "`", "a\nb", "a_b"],
    );
    let upper = CodeLanguage::try_from("Rust".to_owned()).unwrap();
    assert_eq!(upper.as_str(), "rust");
}

#[test]
fn a_generated_id_is_valid_and_new() {
    let ids: BTreeSet<_> = (0..10_000).map(|_| BlockId::generate()).collect();
    assert_eq!(ids.len(), 10_000);
    for id in ids {
        assert_eq!(BlockId::try_from(id.as_str().to_owned()), Ok(id));
    }
}

#[test]
fn ids_are_branded_and_no_type_is_any_or_bigint() {
    let config = ts_rs::Config::new();
    assert_eq!(
        BlockId::decl(&config),
        r#"type BlockId = { "__brand": "BlockId" } & string;"#
    );
    for (declared, plain) in [
        (Indent::decl(&config), "type Indent = number;"),
        (LinkHref::decl(&config), "type LinkHref = string;"),
        (CodeLanguage::decl(&config), "type CodeLanguage = string;"),
    ] {
        assert_eq!(declared, plain);
    }
    let all = [
        Block::decl(&config),
        BlockContent::decl(&config),
        TableRow::decl(&config),
        TableCell::decl(&config),
        Inline::decl(&config),
        Mark::decl(&config),
    ]
    .join("\n");
    for weak in ["bigint", "any", "unknown"] {
        let mut words = all.split(|c: char| !c.is_alphanumeric());
        assert!(!words.any(|word| word == weak), "{all}");
    }
    assert!(
        all.contains(r#""type": "page_link", page_id: PageId"#),
        "{all}"
    );
}

#[test]
fn a_line_of_text_tells_its_kind() {
    let blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    let kind_of = |block: &Block| {
        let line = block.content.as_line().map(|(kind, _)| kind);
        let link = block.content.as_shown_link().map(|(kind, _)| kind);
        // Never both: a block that shows its link as something else has no line to read.
        assert!(line.is_none() || link.is_none());
        line.or(link)
    };
    let kinds = blocks.iter().filter_map(kind_of);
    let kinds: BTreeSet<_> = kinds.map(TextKind::as_str).collect();
    let all: BTreeSet<_> = TextKind::ALL.iter().map(|kind| kind.as_str()).collect();
    assert_eq!(kinds, all);
    for block in &blocks {
        let json = serde_json::to_value(&block.content).unwrap();
        if let Some(kind) = kind_of(block) {
            assert_eq!(json["type"], kind.as_str());
        }
    }
}

#[test]
fn a_block_that_shows_a_link_takes_only_an_address_of_the_web() {
    for kind in ["link_preview", "embed"] {
        let block = |href: &str| json!({ "type": kind, "href": href });
        assert!(is_read::<BlockContent>(block("https://example.org/trip")));
        for bad in [
            "",
            "example.org",
            "mailto:ana@example.org",
            "zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
            "javascript:alert(1)",
            "https://example.org/a b",
        ] {
            assert!(!is_read::<BlockContent>(block(bad)), "{kind} {bad:?}");
        }
        assert!(!is_read::<BlockContent>(json!({ "type": kind })));
    }
}

#[test]
fn heading_levels_count_from_one() {
    let numbers =
        [HeadingLevel::One, HeadingLevel::Two, HeadingLevel::Three].map(HeadingLevel::number);
    assert_eq!(numbers, [1, 2, 3]);
}
