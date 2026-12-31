use zettel_api::{BlockColor, OptionId, PropertyHome, PropertyId, PropertyOption};

use super::*;

#[test]
fn a_number_is_written_as_somebody_would() {
    for (value, words) in [
        (0.1 + 0.2, "0.3"),
        (1200.0, "1200"),
        (-4.5, "-4.5"),
        (99.99 * 3.0, "299.97"),
    ] {
        assert_eq!(number(value), words);
    }
}

#[test]
fn a_long_text_is_one_line_and_cut_between_characters() {
    assert_eq!(on_one_line("a\n b\tc", 9), "a b c");
    assert_eq!(on_one_line("éééé", 5), "éé…");
}

fn select(name: &str, options: usize) -> Property {
    let options = (0..options).map(|number| PropertyOption {
        id: OptionId::generate(),
        name: format!("O{number}").try_into().unwrap(),
        color: BlockColor::Grey,
    });
    Property {
        id: PropertyId::generate(),
        name: name.to_owned().try_into().unwrap(),
        kind: PropertyKind::Select,
        options: Some(options.collect()),
        relates_to: None,
        home: PropertyHome::Workspace,
        database_id: None,
    }
}

#[test]
fn columns_say_what_they_can_have_and_when_that_is_not_all() {
    assert_eq!(
        columns(&[select("Status", 2)], 100),
        "- Status: one of: O0, O1\n"
    );
    assert!(can_have(&select("Status", 0)).contains("no options"));
    let many = can_have(&select("Status", MOST_OPTIONS + 3));
    assert!(many.ends_with(", and 3 more"), "{many}");
    let two = [select("A", 1), select("B", 1), select("C", 1)];
    assert_eq!(columns(&two, 20), "- A: one of: O0\n- and 2 more columns\n");
}
