//! The top of a Markdown page, read by a reader of YAML and by a reader of JSON.

use proptest::prelude::*;
use serde_json::Value;
use zettel_api::{ExportFormat, OtherName, PageTitle, TagName};

use crate::support::{Setting, Sheet, tag, tag_id, texts, written};

/// What YAML allows in a stream: `c-printable`, the first rule of the grammar of YAML 1.2.2. A line ends with
/// U+000A alone here, so that no reader makes a space of anything else.
fn is_printed_by_yaml(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | ' '..='~'
            | '\u{a0}'..='\u{2027}'
            | '\u{202a}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fefe}'
            | '\u{ff00}'..='\u{fffd}'
            | '\u{10000}'..='\u{10ffff}'
    )
}

/// Texts of what YAML takes for something else than a text, or does not take, and of what Markdown takes for
/// HTML or a link; and any other text.
fn any_text() -> impl Strategy<Value = String> {
    let taken_for_another = "(null|~|true|No|yes|123|1e3|0x10|2026-12-28|12:30:00|---|\\.\\.\\.|- item|a: b|# x|&anchor|\\*alias|!tag|\\||>|\\{a: b\\}|\\[x\\])";
    prop_oneof![
        "[\u{fffe}\u{ffff}\u{fdd0}\u{fdef}\u{feff}\u{1fffe}\u{10ffff}\u{1f600}<>&\\[\\]\"\\\\'#:{},*!|%@`~ a-z0-9-]{1,30}",
        taken_for_another,
        "\\PC{1,60}",
    ]
}

/// The lines between the two lines of dashes.
fn top_of(markdown: &str) -> &str {
    let (top, _) = markdown
        .strip_prefix("---\n")
        .unwrap()
        .split_once("---\n\n")
        .unwrap();
    top
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    /// Whatever a title, another name of a page or the name of a tag is, of those that the API takes: a reader
    /// of YAML finds the same texts at the top of the page, and so does a reader of JSON in each line.
    #[test]
    fn the_top_of_a_page_is_read_back_as_the_same_texts(
        title in any_text().prop_filter_map("no title", |text| PageTitle::try_from(text).ok()),
        others in prop::collection::vec(any_text().prop_filter_map("no name", |text| OtherName::try_from(text).ok()), 0..3),
        tags in prop::collection::vec(any_text().prop_filter_map("no tag", |text| TagName::try_from(text).ok()), 0..3),
    ) {
        let mut setting = Setting::new(ExportFormat::Markdown);
        setting.tags = (1..).zip(&tags).map(|(number, name)| tag(number, name.as_str())).collect();
        let mut sheet = Sheet::new(1, None, title.as_str(), Vec::new());
        sheet.other_names = others.iter().map(|name| name.as_str().to_owned()).collect();
        sheet.tags = (1..).zip(&tags).map(|(number, _)| tag_id(number)).collect();
        let files = texts(&written(&setting, &[sheet]));
        let pages: Vec<&String> = files.iter().filter(|(name, _)| name.ends_with(".md")).map(|(_, text)| text).collect();
        prop_assert_eq!(pages.len(), 1);
        let top = top_of(pages[0]);

        let odd: Vec<char> = top.chars().filter(|c| !is_printed_by_yaml(*c)).collect();
        prop_assert!(odd.is_empty(), "YAML does not allow {odd:?} in {top:?}");
        let texts_of = |names: Vec<&str>| (!names.is_empty()).then(|| Value::from(names));
        let wanted = [
            ("title", Some(Value::from(title.as_str()))),
            ("aliases", texts_of(others.iter().map(OtherName::as_str).collect())),
            ("tags", texts_of(tags.iter().map(TagName::as_str).collect())),
        ];
        let as_yaml: Value = serde_saphyr::from_str(top).unwrap();
        for (name, wanted) in wanted {
            prop_assert_eq!(as_yaml.get(name), wanted.as_ref(), "{} as YAML in {:?}", name, top);
            let line = top.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "));
            let as_json = line.map(|line| serde_json::from_str::<Value>(line).unwrap());
            prop_assert_eq!(as_json, wanted, "{} as JSON in {:?}", name, top);
        }
    }
}
