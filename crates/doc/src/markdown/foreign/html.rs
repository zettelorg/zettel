//! The few pieces of HTML in Markdown that mean something on a page: comments and pictures.

use super::super::{ICON, SEPARATOR};
use super::{Changed, Changes};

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

/// Takes the comments out, and tells of each. The two that mean something to a page stay.
pub(super) fn without_comments(html: &str, changed: &mut Changes) -> String {
    let (mut kept, mut rest) = (String::new(), html);
    while let Some(at) = rest.find("<!--") {
        let (before, from) = rest.split_at(at);
        kept.push_str(before);
        let end = from.find("-->").map(|end| end + "-->".len());
        let (comment, after) = from.split_at(end.unwrap_or(from.len()));
        if end.is_none() || [ICON, SEPARATOR].contains(&comment) {
            kept.push_str(comment);
        } else {
            let text = comment.trim_start_matches("<!--").trim_end_matches("-->");
            changed.tell(Changed::CommentRemoved, text);
        }
        rest = after;
    }
    kept.push_str(rest);
    kept
}

/// What some HTML shows that is nothing but pictures.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Pictures {
    pub(super) all: Vec<Picture>,
    /// How many other files there are for the same pictures, for a dark screen or a large one. No page has a place for them.
    pub(super) versions: usize,
}

/// Elements that say only where their content stands. What is not among them means something, and whoever wrote it has to
/// find it on the page.
const WRAPPERS: [&str; 18] = [
    "p", "div", "center", "span", "figure", "picture", "br", "b", "strong", "i", "em", "font",
    "h1", "h2", "h3", "h4", "h5", "h6",
];

/// The pictures in some HTML, if there is nothing in it but these, the links that they are in and [`WRAPPERS`].
pub(super) fn only_pictures(html: &str) -> Option<Pictures> {
    let (mut pictures, mut rest, mut link) = (Pictures::default(), html, None);
    let mut in_picture = false;
    while let Some((before, from)) = rest.split_once('<') {
        let (tag, after) = tag(from).filter(|_| before.trim().is_empty())?;
        rest = after;
        let is_end = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split(char::is_whitespace);
        let name = name.map(|name| name.trim_end_matches('/')).next();
        let name = name.unwrap_or_default().to_ascii_lowercase();
        match (&*name, is_end) {
            ("img", false) => {
                let (picture, versions) = picture(tag)?;
                pictures.versions += versions;
                pictures.all.push(Picture {
                    link: link.take(),
                    ..picture
                });
            }
            // A link that no picture has taken is one that nobody would see.
            ("a", _) if link.is_some() => return None,
            ("a", false) => link = attribute(tag, "href"),
            ("a", true) => {}
            ("source", false) if in_picture => pictures.versions += 1,
            (name, _) if WRAPPERS.contains(&name) => {
                in_picture = match name {
                    "picture" => !is_end,
                    _ => in_picture,
                };
            }
            _ => return None,
        }
    }
    let is_all = rest.trim().is_empty() && link.is_none() && !pictures.all.is_empty();
    is_all.then_some(pictures)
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

/// A picture, and how many other files there are for it. `None` if it has no address.
fn picture(tag: &str) -> Option<(Picture, usize)> {
    let mut picture = Picture::default();
    let mut versions = 0;
    each_attribute(tag, |name, value| match name {
        "src" => picture.address = text(value),
        "alt" => picture.alt = text(value),
        "width" => picture.width = value.trim_end_matches("px").parse().ok(),
        "srcset" => versions = 1,
        _ => {}
    });
    (!picture.address.is_empty()).then_some((picture, versions))
}

fn attribute(tag: &str, wanted: &str) -> Option<String> {
    let mut found = None;
    each_attribute(tag, |name, value| {
        if name == wanted {
            found = Some(text(value));
        }
    });
    found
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
