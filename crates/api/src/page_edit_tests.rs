use serde_json::{Value, json};

use super::*;

fn title(text: &str) -> PageTitle {
    PageTitle::try_from(text.to_owned()).unwrap()
}

fn known(titles: &[&str]) -> KnownTitles {
    let titles: Vec<_> = titles.iter().map(|it| title(it)).collect();
    KnownTitles::try_from(titles).unwrap()
}

/// What a body means, or the field that is wrong.
fn read(body: Value) -> Result<PageEdit, &'static str> {
    let said: ChangePage = serde_json::from_value(body).unwrap();
    PageEdit::try_from(said).map_err(|WrongField { field, .. }| field)
}

/// Every way to give or leave out each of the four fields. What is said is changed, and nothing else.
#[test]
fn whatever_is_said_is_changed_together() {
    let fish = Icon::try_from("\u{1f41f}".to_owned()).unwrap();
    let names = vec![OtherName::try_from("Pisces".to_owned()).unwrap()];
    for number in 0..16_u32 {
        let is_said = |bit: u32| number & (1 << bit) != 0;
        let said = ChangePage {
            title: is_said(0).then(|| title("Fish")),
            icon: is_said(1).then(|| IconOrNone::from(Some(fish.clone()))),
            other_names: is_said(2).then(|| names.clone()),
            expected_titles: is_said(3).then(|| known(&["Fi"])),
            ..ChangePage::default()
        };
        match PageEdit::try_from(said.clone()) {
            Ok(edit) => {
                assert_eq!(edit.title().map(|it| &it.title), said.title.as_ref());
                let expected = edit.title().and_then(|it| it.expected.as_ref());
                assert_eq!(expected, said.expected_titles.as_ref());
                assert_eq!(edit.icon(), said.icon.as_ref());
                assert_eq!(edit.other_names(), said.other_names.as_deref());
                assert_eq!(ChangePage::from(edit), said);
            }
            Err(WrongField { field, .. }) => {
                let is_about_nothing = number == 0;
                assert!(is_about_nothing || (is_said(3) && !is_said(0)), "{said:?}");
                let expected = if is_about_nothing {
                    "title"
                } else {
                    "expected_titles"
                };
                assert_eq!(field, expected);
            }
        }
    }
}

/// Many programs send what they leave out as `null`, so nothing is ever cleared by that.
#[test]
fn null_leaves_a_thing_as_it_is_and_an_empty_one_takes_it_away() {
    let all_null = json!({ "title": null, "icon": null, "other_names": null, "expected_titles": null, "edit": null,
                           "expected": null });
    assert_eq!(read(all_null), Err("title"));
    let renamed = json!({ "title": "Fish", "icon": null, "other_names": null });
    let renamed = read(renamed).unwrap();
    assert_eq!(renamed, PageEdit::of_title(title("Fish"), None));
    let cleared = read(json!({ "icon": "", "other_names": [] })).unwrap();
    assert_eq!(cleared.icon(), Some(&IconOrNone::NONE));
    assert_eq!(cleared.other_names(), Some(&[][..]));
    // A page may be without a title too.
    assert_eq!(
        read(json!({ "title": "" })),
        Ok(PageEdit::of_title(title(""), None))
    );
}

/// The web app of before sends this from a tab that was open when the server was updated.
#[test]
fn a_new_title_in_the_words_of_before_is_the_same() {
    for (expected, known) in [
        (json!(null), None),
        (json!(["Fi", ""]), Some(known(&["Fi", ""]))),
        (json!([]), Some(known(&[]))),
    ] {
        let old = json!({ "edit": "set_title", "title": "Fish", "expected": expected });
        assert_eq!(read(old), Ok(PageEdit::of_title(title("Fish"), known)));
    }
    for (old, field) in [
        (json!({ "edit": "clear_icon" }), "edit"),
        (json!({ "edit": "set_icon", "icon": "\u{1f41f}" }), "edit"),
        (json!({ "edit": "set_title" }), "title"),
        // Nobody has ever sent these.
        (json!({ "title": "Fish", "expected": ["Fi"] }), "expected"),
        (
            json!({ "edit": "set_title", "title": "Fish", "expected": ["Fi"], "expected_titles": ["Fi"] }),
            "expected",
        ),
        (
            json!({ "edit": "set_title", "title": "Fish", "expected": vec!["x"; 21] }),
            "expected",
        ),
    ] {
        assert_eq!(read(old.clone()), Err(field), "{old}");
    }
}

/// The type trims them, so they are compared in the form in which titles are stored.
#[test]
fn a_new_title_may_name_up_to_twenty_titles() {
    let read = |titles: Value| {
        let body = json!({ "title": "New", "expected_titles": titles });
        serde_json::from_value::<ChangePage>(body)
    };
    let said = read(json!([" Fish ", ""]))
        .unwrap()
        .expected_titles
        .unwrap();
    let known: Vec<&str> = said.as_slice().iter().map(PageTitle::as_str).collect();
    assert_eq!(known, ["Fish", ""]);
    for (count, is_fine) in [(0, true), (20, true), (21, false)] {
        assert_eq!(read(json!(vec!["x"; count])).is_ok(), is_fine, "{count}");
    }
    for bad in [json!("x"), json!(["a\nb"])] {
        assert!(read(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn a_page_has_a_bounded_number_of_other_names() {
    for (count, is_fine) in [(0, true), (10, true), (11, false)] {
        let body = json!({ "other_names": vec!["Fish"; count] });
        let read = serde_json::from_value::<ChangePage>(body);
        assert_eq!(read.is_ok(), is_fine, "{count}: {read:?}");
    }
}

#[test]
fn an_icon_is_an_emoji_or_nothing() {
    let read = |text: &str| serde_json::from_value::<IconOrNone>(json!(text));
    assert_eq!(read("").unwrap(), IconOrNone::NONE);
    let fish = read("\u{1f41f}").unwrap();
    assert_eq!(fish.icon().map(Icon::as_str), Some("\u{1f41f}"));
    for icon in [fish, IconOrNone::NONE] {
        assert_eq!(serde_json::to_value(&icon).unwrap(), json!(icon.as_str()));
    }
    for bad in [" ", "x", "\u{1f41f} "] {
        assert!(read(bad).is_err(), "{bad:?}");
    }
}

/// What an answer says about before is a change that brings it back.
#[test]
fn what_was_there_is_sent_back_as_it_is() {
    let was = PageWas {
        title: Some(title("Budget")),
        icon: Some(IconOrNone::NONE),
        other_names: Some(Vec::new()),
    };
    let written = serde_json::to_value(&was).unwrap();
    assert_eq!(
        written,
        json!({ "title": "Budget", "icon": "", "other_names": [] })
    );
    let edit = read(written).unwrap();
    assert_eq!(edit.title().map(|it| &it.title), was.title.as_ref());
    assert_eq!(edit.icon(), was.icon.as_ref());
    assert_eq!(edit.other_names(), was.other_names.as_deref());
    assert_eq!(PageWas::default().if_any(), None);
}
