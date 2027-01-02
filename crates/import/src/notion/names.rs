//! What the name of a file says in an export of Notion: `Trip 0123…cdef.md` is the page "Trip" with that id.

/// How long an id is, in hexadecimal digits.
const ID: usize = 32;

/// The id at the end of a text, with hyphens or without, and what stands before it.
fn at_end(text: &str) -> Option<(&str, String)> {
    let mut id = String::with_capacity(ID);
    for (at, c) in text.char_indices().rev() {
        match c {
            '0'..='9' | 'a'..='f' => id.push(c),
            '-' if !id.is_empty() => {}
            _ => return None,
        }
        if id.len() == ID {
            let before = text.get(..at)?;
            let is_alone = !before.ends_with(|c: char| c.is_ascii_alphanumeric());
            return is_alone.then(|| (before, id.chars().rev().collect()));
        }
    }
    None
}

/// The title and the id of a page or a folder whose file has this name, without its ending. Notion shortens titles there.
pub(super) fn named(stem: &str) -> (&str, Option<String>) {
    match at_end(stem) {
        Some((title, id)) => (title.trim(), Some(id)),
        None => (stem.trim(), None),
    }
}

/// An id alone, as an element of HTML has it.
pub(crate) fn id(text: &str) -> Option<String> {
    let (before, id) = at_end(text.trim())?;
    before.is_empty().then_some(id)
}

/// The page that an address leads to, if it says one: `https://www.notion.so/team/Trip-0123…cdef?pvs=4`, or the way to a file.
pub(crate) fn in_address(address: &str) -> Option<String> {
    let path = address.split(['?', '#']).next()?;
    let web = ["https://", "http://"];
    if let Some(rest) = web.iter().find_map(|web| path.strip_prefix(web)) {
        let host = rest.split('/').next()?;
        let is_of = |site: &str| {
            let sub = host.strip_suffix(site);
            sub.is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
        };
        if !["notion.so", "notion.site", "notion.com"]
            .into_iter()
            .any(is_of)
        {
            return None;
        }
    } else if path.split('/').next()?.contains(':') {
        // Neither an address of the web nor the way to a file.
        return None;
    }
    let name = path.trim_end_matches('/').rsplit('/').next()?;
    let (stem, _ending) = split(name);
    at_end(stem.trim_end_matches("_all")).map(|(_, id)| id)
}

/// A name without what is after its last dot, and that, if it is the ending of a page or a table.
pub(super) fn split(name: &str) -> (&str, Option<Ending>) {
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return (name, None);
    };
    let is = |known: &str| ending.eq_ignore_ascii_case(known);
    let ending = if is("md") {
        Ending::Markdown
    } else if is("html") {
        Ending::Html
    } else if is("csv") {
        Ending::Table
    } else {
        return (name, None);
    };
    (stem, Some(ending))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    Markdown,
    Html,
    Table,
}

/// What the list of all pages is called that is at the top of an export.
pub(super) const INDEX: &str = "index.html";

/// Whether these are the files of an export of Notion: at least half of the pages and tables have an id.
pub(crate) fn is_export<'p>(paths: impl Iterator<Item = &'p str>) -> bool {
    let (mut with_id, mut without) = (0_usize, 0_usize);
    for path in paths.filter(|path| !crate::vault::is_hidden(path)) {
        let name = path.rsplit('/').next().unwrap_or(path);
        if let (stem, Some(_)) = split(name)
            && name != INDEX
        {
            match at_end(stem.trim_end_matches("_all")).is_some() {
                true => with_id += 1,
                false => without += 1,
            }
        }
    }
    with_id > 0 && with_id >= without
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const DASHED: &str = "01234567-89ab-cdef-0123-456789abcdef";

    #[test]
    fn a_name_has_a_title_and_an_id() {
        let some = Some(A.to_owned());
        assert_eq!(
            named(&format!("Trip to Rome {A}")),
            ("Trip to Rome", some.clone())
        );
        assert_eq!(named(A), ("", some.clone()));
        assert_eq!(named("Trip"), ("Trip", None));
        assert_eq!(named(&format!("x{A}")).1, None, "it is longer than an id");
        assert_eq!(id(DASHED), some);
        assert_eq!(id(&format!("x {A}")), None);
    }

    #[test]
    fn an_address_can_lead_to_a_page() {
        let some = Some(A.to_owned());
        for address in [
            format!("https://www.notion.so/team/Trip-{A}?pvs=21#x"),
            format!("https://team.notion.site/{DASHED}"),
            format!("Trip%20{A}/Hotel%20{A}.md"),
            format!("../Tasks%20{A}_all.csv"),
        ] {
            assert_eq!(in_address(&address.replace("%20", " ")), some, "{address}");
        }
        for address in [
            format!("https://example.org/{A}"),
            format!("https://evilnotion.so/{A}"),
            format!("zettel:page/{DASHED}"),
            format!("ftp://notion.so/{A}"),
            "https://www.notion.so/product".to_owned(),
            "Trip.md".to_owned(),
        ] {
            assert_eq!(in_address(&address), None, "{address}");
        }
    }

    #[test]
    fn an_export_is_known_by_the_ids_in_it() {
        let page = format!("Export/Trip {A}.md");
        let table = format!("Export/Tasks {A}_all.csv");
        assert!(is_export(
            [&*page, "Export/index.html", "Export/x.png"].into_iter()
        ));
        assert!(is_export([&*table].into_iter()));
        assert!(!is_export([&*page, "a.md", "b.md"].into_iter()));
        assert!(!is_export(["index.html"].into_iter()));
        assert!(!is_export([&*format!("Trip {A}.pdf")].into_iter()));
    }
}
