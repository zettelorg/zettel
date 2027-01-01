//! The few pieces of HTML in Markdown that mean something on a page: comments and pictures.

use super::super::{ICON, SEPARATOR};

/// A picture, as its tag says it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) address: String,
    pub(super) alt: String,
    /// In pixels.
    pub(super) width: Option<u32>,
    /// Where the link leads that it is in. Of several in one link the first has it.
    pub(super) link: Option<String>,
}

/// Takes the comments out, and says how many there were. The two that mean something to a page stay.
pub(super) fn without_comments(html: &str) -> (String, usize) {
    let (mut kept, mut rest, mut comments) = (String::new(), html, 0);
    while let Some(at) = rest.find("<!--") {
        let (before, from) = rest.split_at(at);
        kept.push_str(before);
        let end = from.find("-->").map(|end| end + "-->".len());
        let (comment, after) = from.split_at(end.unwrap_or(from.len()));
        if end.is_none() || [ICON, SEPARATOR].contains(&comment) {
            kept.push_str(comment);
        } else {
            comments += 1;
        }
        rest = after;
    }
    kept.push_str(rest);
    (kept, comments)
}

/// The pictures in some HTML that has nothing else to read.
pub(super) fn only_pictures(html: &str) -> Vec<Picture> {
    let (mut pictures, mut rest, mut link) = (Vec::new(), html, None);
    while let Some((before, from)) = rest.split_once('<') {
        let Some((tag, after)) = tag(from).filter(|_| before.trim().is_empty()) else {
            return Vec::new();
        };
        let name = tag.split(char::is_whitespace).next().unwrap_or_default();
        if name.eq_ignore_ascii_case("a") {
            each_attribute(tag, |name, value| {
                if name == "href" {
                    link = Some(text(value));
                }
            });
        } else if name.eq_ignore_ascii_case("/a") {
            link = None;
        }
        pictures.extend(picture(tag).map(|picture| Picture {
            link: link.take(),
            ..picture
        }));
        rest = after;
    }
    match rest.trim().is_empty() {
        true => pictures,
        false => Vec::new(),
    }
}

/// What stands between `<` and `>`, and what comes after it.
fn tag(html: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    for (at, c) in html.char_indices() {
        match (quote, c) {
            (None, '>') => return Some((html.get(..at)?, html.get(at + 1..)?)),
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None | Some(_), _) => {}
        }
    }
    None
}

fn picture(tag: &str) -> Option<Picture> {
    let (name, _) = tag.split_once(char::is_whitespace)?;
    if !name.eq_ignore_ascii_case("img") {
        return None;
    }
    let mut picture = Picture::default();
    each_attribute(tag, |name, value| match name {
        "src" => picture.address = text(value),
        "alt" => picture.alt = text(value),
        "width" => picture.width = value.trim_end_matches("px").parse().ok(),
        _ => {}
    });
    (!picture.address.is_empty()).then_some(picture)
}

/// Hands over the attributes of a tag, each with its name in small letters.
fn each_attribute(tag: &str, mut take: impl FnMut(&str, &str)) {
    let Some((_, mut rest)) = tag.split_once(char::is_whitespace) else {
        return;
    };
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            break;
        }
        let end = rest.find(|c: char| c.is_whitespace() || c == '=');
        let (name, after) = rest.split_at(end.unwrap_or(rest.len()).max(1));
        let (value, after) = match after.trim_start().strip_prefix('=') {
            Some(value) => value_in(value.trim_start()),
            None => ("", after),
        };
        take(&name.to_ascii_lowercase(), value);
        rest = after;
    }
}

fn value_in(rest: &str) -> (&str, &str) {
    for quote in ['"', '\''] {
        if let Some(inside) = rest.strip_prefix(quote) {
            return inside.split_once(quote).unwrap_or((inside, ""));
        }
    }
    rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()))
}

/// The value of an attribute without the few names of characters that addresses and short texts have.
fn text(value: &str) -> String {
    let named = [
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ];
    let plain = |text: String, (name, c): (&str, &str)| text.replace(name, c);
    named.into_iter().fold(value.to_owned(), plain)
}

/// Whether a tag is one that a page reads or that has nothing to say, or the end of one that was counted.
pub(super) fn is_known(tag: &str) -> bool {
    let name = tag.trim_start_matches('<');
    let name = name
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '/')
        .next();
    let name = name.unwrap_or_default().trim_end_matches('/');
    name.starts_with('/')
        || ["u", "br"]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
}
