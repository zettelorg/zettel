//! No word of a page or a cell is gone without a line in the report: a word is put at each place of an export, and looked for.

use super::*;

/// All that somebody finds after the import, and all that is told of it.
fn result(files: &[File]) -> Result<(String, Vec<(W, u32)>)> {
    let zip = of(files)?;
    let mut session = session(zip.clone())?;
    let found = read(zip)?;
    let (mut text, mut told) = (String::new(), Tally::default());
    for item in &found.items {
        text.push_str(&format!("{:?}\n", item.title));
        told.add_all(&Tally::from_counts(&item.warnings));
        if !matches!(item.state, zettel_db::imports::NewItemState::Pending { .. }) {
            continue;
        }
        let whole = made(&mut session, item.ordinal.0)?;
        text.push_str(&format!("{:?}\n", whole.parts));
        told.add_all(&whole.tally);
        text.push_str(&format!("{:?}\n", whole.tally.details()));
    }
    let told = told.counts().into_iter().map(|it| (it.warning, it.count));
    Ok((text, told.collect()))
}

/// What Notion says for itself, or says twice: how a formula is drawn, icons, the rows of a database that have a page, and the title of
/// another page in a link to it.
const SAID_ELSEWHERE: [(&str, &str); 8] = [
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
        && ["Tomato: red", "Basil", "North"]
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

/// The places of these files from which a word is gone and nothing says so.
fn gone(files: &[File], word: &str) -> Result<Vec<String>> {
    let (_, before) = result(files)?;
    let mut gone = Vec::new();
    for (at, (path, bytes)) in files.iter().enumerate() {
        let has_text = [".html", ".md", ".csv"].iter().any(|it| path.ends_with(it));
        if !has_text || NO_TEXT.iter().any(|it| path.ends_with(it)) {
            continue;
        }
        let text = String::from_utf8(bytes.clone())?;
        for place in places(path, &text) {
            let (from, to) = text.split_at(place);
            let mut files = files.to_vec();
            files[at].1 = format!("{from}{word}{to}").into_bytes();
            let (found, told) = result(&files)?;
            if !found.contains(word) && told == before {
                let near: String = to.chars().take(30).collect();
                let begin = from.char_indices().rev().nth(60).map_or(0, |(at, _)| at);
                gone.push(format!("{path}: {}|{near}", &from[begin..]));
            }
        }
    }
    Ok(gone)
}

#[test]
fn no_word_is_gone_without_a_word() -> Result<()> {
    for files in [markdown(), html()] {
        // A word, and a sign that is none.
        for word in ["zq7x", "§"] {
            let gone = gone(&files, word)?;
            assert!(
                gone.is_empty(),
                "{} places:\n{}",
                gone.len(),
                gone.join("\n")
            );
        }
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
    let (text, told) = result(&[(format!("Long {ID}.html"), html.into_bytes())])?;
    for words in [
        "ana@example.org by May 4, 2026",
        "1.234,567",
        " Yes",
        "the end",
        "note",
        "Text",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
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
    let (text, told) = result(&[(format!("T {ID}.csv"), table)])?;
    for words in [
        "Caf\u{e9}",
        "Cafe (2)",
        "one",
        "two",
        "four",
        "five",
        "Project",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
    for warning in [W::PropertiesLeftOut, W::InvalidUtf8, W::LayoutLost] {
        assert!(told.contains(&(warning, 1)), "{warning:?}: {told:?}");
    }
    Ok(())
}
