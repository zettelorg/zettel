//! What the cells of a column say, and that each is read back as it was written.

use proptest::prelude::*;

use super::*;

const A: &str = "0123456789abcdef0123456789abcdef";

fn kind(cells: &[&str]) -> (ColumnKind, bool) {
    let raw: Vec<Raw> = cells
        .iter()
        .map(|cell| Raw::of((*cell).to_owned()))
        .collect();
    let told: Vec<&Raw> = raw.iter().filter(|cell| !cell.is_empty()).collect();
    let find = |id: &str| (id == A).then_some(3);
    kind_of(Hint::Unknown, &told, (cells.len(), &find))
}

#[test]
fn a_column_is_what_all_of_its_cells_are() {
    use ColumnKind as K;
    let relation = format!("Hotel (Places/Hotel%20{A}.md), Inn (Places/Inn%20{A}.md)");
    let gone = "Hotel (Places/Hotel%20ffffffffffffffffffffffffffffffff.md)";
    for (cells, expected) in [
        (vec!["Yes", "No"], K::Checkbox),
        (vec!["Yes", "", "No"], K::Text),
        (vec!["1", "-2.5", "", "0.25", "1000000"], K::Number),
        (vec!["1", "007"], K::Text),
        (vec!["4915112345678"], K::Text),
        (vec!["1,5", "2"], K::Text),
        (vec!["$3"], K::Text),
        (
            vec!["May 4, 2026", "", "May 5, 2026 → May 6, 2026"],
            K::Date,
        ),
        (vec!["May 4, 2026", "May 4, 2026 9:30 AM"], K::Text),
        (vec!["https://example.org/a", "http://example.org"], K::Url),
        (vec!["https://example.org a"], K::Text),
        (vec![&*relation], K::Relation),
        (vec!["Done", "Doing", "Done", "Doing"], K::Select),
        (vec!["Done", "Doing", "To do"], K::Text),
        (vec!["a, b", "a", "b"], K::MultiSelect),
        (vec!["Well, no.", "Well, no.", "Well, no."], K::Text),
        (vec!["", ""], K::Text),
    ] {
        assert_eq!(kind(&cells), (expected, false), "{cells:?}");
    }
    assert_eq!(kind(&[gone, gone]), (K::Text, true));
}

#[test]
fn a_long_relation_is_read_once() {
    let one = format!("Hotel (old) (Places/Hotel%20{A}.md)");
    let all = vec![one; 2_000].join(", ");
    let mut looked_at = 0;
    let ids = related_in(&all, &mut looked_at).unwrap();
    assert_eq!((ids.len(), looked_at), (2_000, 4_000));
    let (none, mut looked_at) = (")".repeat(10_000), 0);
    assert_eq!(related_in(&none, &mut looked_at), None);
    assert_eq!(looked_at, 10_000);
}

#[test]
fn what_html_says_holds_if_the_cells_agree() {
    let cell = |text: &str| Raw::of(text.to_owned());
    let of = |class: &str, text: &str| kind_of(Hint::of(class), &[&cell(text)], (1, &|_| None));
    use ColumnKind as K;
    assert_eq!(
        of("property-row property-row-number", "1,234.5"),
        (K::Number, false)
    );
    assert_eq!(of("typesNumber", "R$67.3"), (K::Text, true));
    assert_eq!(of("typesStatus", "Done"), (K::Select, false));
    assert_eq!(of("typesMultipleSelect", "a, b"), (K::MultiSelect, false));
    assert_eq!(of("typesFormula", "1"), (K::Text, true));
    assert_eq!(of("typesPhoneNumber", "1"), (K::Text, false));
    assert_eq!(
        of("property-row-auto_increment_id", "TASK-1"),
        (K::Text, false)
    );
    assert_eq!(
        of("property-row-auto_increment_id", "1"),
        (K::Number, false)
    );
    assert_eq!(of("typesDate", "May 4, 2026 9:30 AM"), (K::Text, true));
    assert_eq!(of("", "x"), (K::Text, false));
}

/// A whole number below zero or not, with some digits behind the point, as Notion can write it in a column of numbers.
fn written() -> impl Strategy<Value = (String, String)> {
    let part = prop_oneof![Just(String::new()), "[0-9]{0,2}[1-9]"];
    let parts = (
        any::<bool>(),
        1..1_000_000_000_i64,
        part,
        any::<bool>(),
        0..3_usize,
    );
    parts.prop_map(|(is_below, whole, part, is_grouped, zeros)| {
        let sign = if is_below { "-" } else { "" };
        let digits = whole.to_string();
        let mut shown = digits.clone();
        for at in (1..digits.len())
            .rev()
            .filter(|at| (digits.len() - at) % 3 == 0)
        {
            if is_grouped {
                shown.insert(at, ',');
            }
        }
        let point = |zeros: usize| match part.len() + zeros {
            0 => String::new(),
            _ => format!(".{part}{}", "0".repeat(zeros)),
        };
        (
            format!("{sign}{shown}{}", point(zeros)),
            format!("{sign}{digits}{}", point(0)),
        )
    })
}

/// Something near to what a number, a day or a list of options looks like.
fn near() -> impl Strategy<Value = String> {
    let pieces = prop::sample::select(vec![
        "0",
        "1",
        "00",
        "12",
        "345",
        "1,234",
        ",",
        ", ",
        ".",
        "-",
        "+",
        " ",
        "$",
        "%",
        "e5",
        "@",
        "May 4, 2026",
        "May ",
        "2026",
        "-05-",
        "/05/",
        "\u{2192}",
        " \u{2192} ",
        "9:30",
        " AM",
        "Yes",
        "No",
        "Done",
        "done",
        "a",
        "\u{e9}",
        "http://",
        "example.org",
    ]);
    prop::collection::vec(pieces, 1..6).prop_map(|pieces| pieces.concat())
}

/// What a value looks like once it is stored, in the way that Notion writes it into a CSV.
fn shown(value: &CellValue) -> Vec<String> {
    match value {
        CellValue::Text(text) => vec![text.as_str().to_owned()],
        CellValue::Url(url) => vec![url.as_str().to_owned()],
        CellValue::Number(number) => vec![number.to_string()],
        CellValue::Ticked => vec!["Yes".to_owned()],
        CellValue::Days(first, last) => {
            // From a day to the same one is that day.
            let of_last = days_as_written(last.unwrap_or(*first));
            let of_first = days_as_written(*first);
            let pairs = of_first.iter().flat_map(|first| {
                let both = of_last
                    .iter()
                    .map(move |last| format!("{first}\u{2192}{last}"));
                both.chain(last.is_none().then(|| first.clone()))
            });
            pairs.collect()
        }
        CellValue::Select(name) => vec![name.as_str().to_owned()],
        CellValue::MultiSelect(names) => {
            let names: Vec<&str> = names.iter().map(OptionName::as_str).collect();
            vec![names.join(", ")]
        }
        CellValue::Pages(_) => Vec::new(),
    }
}

fn days_as_written(day: time::Date) -> Vec<String> {
    let (year, month, day) = day.to_calendar_date();
    let (name, number) = (month.to_string(), u8::from(month));
    vec![
        format!("{name}{day},{year:04}"),
        format!("{}{day},{year:04}", &name[..3]),
        format!("{year:04}-{number}-{day}"),
        format!("{year:04}/{number}/{day}"),
    ]
}

/// Days say the same with zeros before them or without, and with any white space. Nothing else does.
fn of_days(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let text = text.replace('@', "").replace("-0", "-").replace("/0", "/");
    text.replace("May0", "May")
}

fn is_read_back(kind: ColumnKind, text: &str, value: &CellValue) -> bool {
    let written = match kind == ColumnKind::Date {
        true => of_days(text),
        false => text.trim().to_owned(),
    };
    shown(value).contains(&written)
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_number_is_read_as_it_was_written((text, plain) in written()) {
        let read = read(ColumnKind::Number, &Raw::of(text.clone()), &|_| None);
        let Some(CellValue::Number(number)) = read else {
            return Err(TestCaseError::fail(text));
        };
        prop_assert_eq!(number.to_string(), plain);
    }

    /// A cell is read back as what stands in it, or its column stays text. The kind of a column in a CSV is a guess, so there it
    /// holds to the letter.
    #[test]
    fn a_guess_changes_no_cell(cells in prop::collection::vec(near(), 1..5), times in 1..4_usize) {
        let cells: Vec<Raw> = cells.iter().cycle().take(cells.len() * times).cloned().map(Raw::of).collect();
        let all: Vec<&Raw> = cells.iter().filter(|cell| !cell.is_empty()).collect();
        let (kind, _) = kind_of(Hint::Unknown, &all, (cells.len(), &|_| None));
        for cell in all {
            if is_unticked(kind, cell) {
                continue;
            }
            let read = read(kind, cell, &|_| None);
            let is_same = read.as_ref().is_some_and(|value| is_read_back(kind, &cell.text, value));
            prop_assert!(is_same, "{:?} is {:?}: {:?}", cell.text, kind, read);
        }
    }

    /// The same where HTML says the kind, but for the commas of thousands and zeros at the end, which are how a column is shown.
    #[test]
    fn a_kind_changes_no_cell(text in near()) {
        use ColumnKind as K;
        let raw = Raw::of(text.clone());
        for kind in [K::Number, K::Date, K::Url, K::Select, K::MultiSelect] {
            let Some(value) = read(kind, &raw, &|_| None).filter(|_| !raw.is_empty()) else {
                continue;
            };
            let plain = match (kind, text.trim().replace(',', "")) {
                (K::Number, plain) if plain.contains('.') => plain.trim_end_matches('0').trim_end_matches('.').to_owned(),
                (K::Number, plain) => plain,
                _ => text.clone(),
            };
            prop_assert!(is_read_back(kind, &plain, &value), "{:?} is {:?}: {:?}", text, kind, value);
        }
    }
}

#[test]
fn what_could_be_another_number_is_text() {
    for text in [
        "1.234,567",
        "1,23",
        "1,2345",
        ",123",
        "1.",
        ".5",
        "-0",
        "0,123",
        "1,234.5,6",
        "1e5",
        "9007199254740993",
    ] {
        assert_eq!(
            read(ColumnKind::Number, &Raw::of(text.to_owned()), &|_| None),
            None,
            "{text}"
        );
    }
    let number = |text: &str| read(ColumnKind::Number, &Raw::of(text.to_owned()), &|_| None);
    assert_eq!(
        number("-1,234,567.50"),
        Some(CellValue::Number(-1_234_567.5))
    );
    // Versions of something, and names that differ in case only.
    assert_eq!(kind(&["1.9", "1.10"]), (ColumnKind::Text, false));
    assert_eq!(
        kind(&["Done", "done", "Done", "done"]),
        (ColumnKind::Text, false)
    );
    assert_eq!(kind(&["a,b", "a,b", "a", "b"]), (ColumnKind::Text, false));
}
