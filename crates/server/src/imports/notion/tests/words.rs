//! No word of a page or a cell is gone without a line in the report, and none is there twice: a word is put at each place of an export,
//! and looked for. So is whatever else can stand in a line: a formula, a person, a day and a link.

use zettel_db::imports::{ImportedColumn, NewItemState};
use zettel_test_support::notion::formula;

use super::*;

/// What an import makes.
struct Made {
    /// The titles, the texts and the values.
    content: String,
    /// The columns with their options, whose names the values have as well.
    columns: String,
    /// What the report says things about.
    about: String,
    told: Vec<(W, u32)>,
}

impl Made {
    fn has(&self, word: &str) -> bool {
        [&self.content, &self.columns, &self.about]
            .iter()
            .any(|it| it.contains(word))
    }

    /// How often somebody reads it.
    fn count(&self, word: &str) -> usize {
        let in_content = self.content.matches(word).count();
        in_content.max(self.columns.matches(word).count())
    }
}

fn result(files: &[File]) -> Result<Made> {
    let mut session = session(of(files)?)?;
    let all = 0..session.export.count();
    let items = session.export.items(all, &|| false)?;
    let (mut content, mut columns, mut about) = (String::new(), String::new(), String::new());
    let mut told = Tally::default();
    for item in &items {
        content.push_str(&format!("{:?}\n", item.title));
        told.add_all(&Tally::from_counts(&item.warnings));
        if !matches!(item.state, NewItemState::Pending { .. }) {
            continue;
        }
        let whole = made(&mut session, item.ordinal.0)?;
        for part in &whole.parts {
            let extras = &part.extras;
            content.push_str(&format!("{:?} {:?}\n", part.blocks, extras.icon));
            content.push_str(&format!("{:?}\n", extras.properties.values));
            let own = extras.properties.database.iter().flat_map(|it| &it.columns);
            let own = own.filter_map(|column| match column {
                ImportedColumn::Own(property) | ImportedColumn::Shared(property) => Some(property),
                ImportedColumn::Tags(_) => None,
            });
            own.for_each(|it| columns.push_str(&format!("{:?} {:?}\n", it.name, it.options)));
        }
        told.add_all(&whole.tally);
        about.push_str(&format!("{:?}\n", whole.tally.details()));
    }
    let told = told.counts().into_iter().map(|it| (it.warning, it.count));
    Ok(Made {
        content,
        columns,
        about,
        told: told.collect(),
    })
}

/// What Notion says for itself, or says twice: how a formula is drawn, icons, the rows of a database that have a page, and the title of
/// another page in a link to it.
const SAID_ELSEWHERE: [(&str, &str); 9] = [
    ("\n\"First", "\",\"cell"),
    ("<style>", "</style>"),
    ("<span data-token-index", "<annotation"),
    ("</annotation>", "\u{FEFF}</span></span>"),
    ("<span class=\"icon", "</span>"),
    ("<svg", "</span>"),
    ("<tr id=\"a0", "</tr>"),
    ("What grows</h4>", "</div>"),
    ("<a href=\"../../Beds", "</a>"),
];

/// Whether what is at this place is a part of a tag, or stands somewhere else as well.
fn is_ours(path: &str, text: &str, at: usize) -> bool {
    let (before, after) = text.split_at(at);
    let last = |sign: &str| before.rfind(sign).map(|found| found + sign.len());
    let is_in = |(from, to): &(&str, &str)| last(from) > last(to);
    let is_in_tag = before.rfind('<') > before.rfind('>') && !path.ends_with(".csv");
    // The title of a page that is there, in the table of a CSV or in a relation.
    let is_title = path.ends_with(".csv")
        && ["Tomato: red", "Basil", "North", "\"First"]
            .iter()
            .any(|title| after.starts_with(title));
    !is_in_tag && !is_title && !SAID_ELSEWHERE.iter().any(is_in)
}

/// The places of a file where a word can stand.
fn places(path: &str, text: &str) -> Vec<usize> {
    let from = text.find("<article").unwrap_or(0);
    let signs = match path.rsplit_once('.') {
        Some((_, "html")) => ['>', ' '],
        Some((_, "csv")) => [',', '\n'],
        _ => ['\n', ' '],
    };
    let begin = usize::from(text.starts_with('\u{FEFF}')) * 3;
    let ends = text.match_indices(signs).map(|(at, _)| at + 1);
    let places = std::iter::once(begin).chain(ends);
    let places = places.filter(|at| *at >= from && is_ours(path, text, *at));
    places.collect()
}

/// Files that are attached as they are, and the table that is a part of the other one.
const NO_TEXT: [&str; 3] = [
    "index.html",
    "seeds.csv",
    "Plants a0000000000000000000000000000003.csv",
];

/// Puts something at each place of these files, and says where `is_right` finds that something is wrong with what is made of it.
fn wrong(
    files: &[File],
    put: impl Fn(&str, &str, usize) -> Option<String>,
    is_right: impl Fn(&Made, &Made) -> Result<(), String>,
) -> Result<Vec<String>> {
    let before = result(files)?;
    let mut wrong = Vec::new();
    for (at, (path, bytes)) in files.iter().enumerate() {
        let has_text = [".html", ".md", ".csv"].iter().any(|it| path.ends_with(it));
        if !has_text || NO_TEXT.iter().any(|it| path.ends_with(it)) {
            continue;
        }
        let text = String::from_utf8(bytes.clone())?;
        for place in places(path, &text) {
            let Some(put) = put(path, &text, place) else {
                continue;
            };
            let (from, to) = text.split_at(place);
            let mut files = files.to_vec();
            files[at].1 = format!("{from}{put}{to}").into_bytes();
            if let Err(why) = is_right(&before, &result(&files)?) {
                let near: String = to.chars().take(30).collect();
                let begin = from.char_indices().rev().nth(60).map_or(0, |(at, _)| at);
                wrong.push(format!("{why}: {path}: {}|{near}", &from[begin..]));
            }
        }
    }
    Ok(wrong)
}

fn assert_none(wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{} places:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Puts this at each place of both forms. The word in it is there once then, or the report says what became of it.
fn is_there_once(put: &str, word: &str) -> Result<()> {
    for files in [markdown(), html()] {
        let put = |_: &str, _: &str, _| Some(put.to_owned());
        assert_none(&wrong(&files, put, |before, made| {
            match made.count(word) {
                0 if !made.has(word) && made.told == before.told => Err("gone".to_owned()),
                0 | 1 => Ok(()),
                more => Err(format!("{more} times")),
            }
        })?);
    }
    Ok(())
}

// Each of them by itself, because they take a while.

#[test]
fn every_word_is_there_once() -> Result<()> {
    is_there_once("zq7x", "zq7x")
}

#[test]
fn every_sign_is_there_once() -> Result<()> {
    is_there_once("§", "§")
}

/// Spaces that are wider than one byte, and signs that other programs take for the end of a line.
#[test]
fn every_word_between_odd_spaces_is_there_once() -> Result<()> {
    let put = "\u{3000}\u{3000}\u{a0}\u{2003}zq7x\u{2028}\u{85}";
    is_there_once(put, "zq7x")
}

/// A formula, a person, a day and a link, as the form of the file has them. `None` where Notion has only plain text.
fn all_of_a_line(path: &str, text: &str, place: usize) -> Option<String> {
    let before = &text[..place];
    let is_in = |from: &str, to: &str| before.rfind(from) > before.rfind(to);
    if path.ends_with(".csv") {
        // The name of the titles is in the report alone.
        let is_first = before.trim_start_matches('\u{FEFF}').is_empty();
        return (!is_first)
            .then(|| "$zf7^2$ $zg7$ @zu7 zt7 zl7 (https://example.org/za7)".to_owned());
    }
    if path.ends_with(".md") {
        let is_plain =
            is_in("[", "](") || is_in("](", ")") || before.matches("```").count() % 2 == 1;
        return (!is_plain)
            .then(|| " $zf7^2$$zg7$ @zu7 zt7 [zl7](https://example.org/za7) ".to_owned());
    }
    // The name of a column, of an option and of a link, code, and the source of a formula.
    let plain = [
        // Where nothing stands but a formula, a file or the rows of a database.
        ("<figure class=\"equation", "</figure>"),
        ("<div class=\"source", "</div>"),
        (
            "class=\"collection-content\">",
            "class=\"collection-title\">",
        ),
        ("</h4>", "</div>"),
        ("<th>", "</th>"),
        ("<span class=\"selected-value", "</span>"),
        ("<a ", "</a>"),
        ("<code", "</code>"),
        ("<pre", "</pre>"),
        ("<annotation", "</annotation>"),
        ("<title>", "</title>"),
    ];
    let is_plain = plain.iter().any(|(from, to)| is_in(from, to));
    // One directly beside the other.
    let formula = formula("zf7^2") + &formula("zg7");
    let formula = formula.replace("drawn", "zd7");
    (!is_plain).then(|| {
        format!("{formula}<span class=\"user\">@zu7</span><time>@zt7</time><a href=\"https://example.org/za7\">zl7</a>")
    })
}

#[test]
fn whatever_stands_in_a_line_is_there_once() -> Result<()> {
    for files in [markdown(), html()] {
        assert_none(&wrong(&files, all_of_a_line, |_, made| {
            let counts = [
                "zf7^2", "zg7", "zf7^2zg7", "zu7", "zt7", "zl7", "za7", "zd7",
            ]
            .map(|it| made.count(it));
            match counts == [1, 1, 0, 1, 1, 1, 1, 0] {
                true => Ok(()),
                false => Err(format!("{counts:?}")),
            }
        })?);
    }
    Ok(())
}

/// A page that is exported alone is a row of a database that nobody has. And its title can be longer than one here.
#[test]
fn a_row_without_its_database_says_what_it_has() -> Result<()> {
    let title = format!("{}the end", "long ".repeat(200));
    let property = |class: &str, name: &str, value: &str| {
        format!(
            "<tr class=\"property-row property-row-{class}\"><th>{name}</th><td>{value}</td></tr>"
        )
    };
    let properties = [
        property(
            "text",
            "Ask",
            "ana@example.org by <time>@May 4, 2026</time>",
        ),
        property("number", "Amount", "1.234,567"),
        property(
            "checkbox",
            "Done",
            "<div class=\"checkbox checkbox-on\"></div>",
        ),
    ];
    let html = format!(
        "<article><header><div class=\"page-header-icon\"><span class=\"icon\">note</span></div><h1 class=\"page-title\">{title}</h1><table class=\"properties\"><tbody>{}</tbody></table></header><div class=\"page-body\"><p>Text</p></div></article>",
        properties.concat()
    );
    let made = result(&[(format!("Long {ID}.html"), html.into_bytes())])?;
    for words in [
        "ana@example.org by May 4, 2026",
        "1.234,567",
        " Yes",
        "the end",
        "note",
        "Text",
    ] {
        assert!(made.has(words), "{words}: {}", made.content);
    }
    let told = made.told;
    assert!(told.contains(&(W::PropertyAsText, 3)), "{told:?}");
    assert!(
        told.iter().any(|(it, _)| *it == W::TitleShortened),
        "{told:?}"
    );
    Ok(())
}

/// A table can have cells without a column, letters that are none, and the same name twice, but for its accents.
#[test]
fn what_is_odd_in_a_table_is_told() -> Result<()> {
    let table = b"Project,Caf\xc3\xa9,Cafe\nTea,one,two,three\nSoup \xff,four,five\n".to_vec();
    let made = result(&[(format!("T {ID}.csv"), table)])?;
    for words in [
        "Caf\u{e9}",
        "Cafe (2)",
        "one",
        "two",
        "four",
        "five",
        "Project",
    ] {
        assert!(made.has(words), "{words}: {}", made.content);
    }
    let told = made.told;
    for warning in [W::PropertiesLeftOut, W::InvalidUtf8, W::LayoutLost] {
        assert!(told.contains(&(warning, 1)), "{warning:?}: {told:?}");
    }
    Ok(())
}

/// Letters that are none are told of in each form.
#[test]
fn a_damaged_page_is_told() -> Result<()> {
    let text =
        b"<article><div class=\"page-body\"><p>Caf\xc3\xa9 \xff</p></div></article>".to_vec();
    for ending in ["html", "md"] {
        let made = result(&[(format!("A {ID}.{ending}"), text.clone())])?;
        assert!(
            made.told.contains(&(W::InvalidUtf8, 1)),
            "{ending}: {:?}",
            made.told
        );
    }
    Ok(())
}
