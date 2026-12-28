//! A page that has come, and what it says about itself.

use std::net::IpAddr;

use url::{Host, Url};
use zettel_reach::unwrapped;

use crate::head::Head;

/// The markup of a page. It takes some milliseconds to read it, so do that away from the threads that serve
/// requests.
#[derive(Debug, Clone)]
pub struct Page {
    /// Where it was in the end.
    url: Url,
    /// What the server says of its letters.
    charset: Option<String>,
    markup: Vec<u8>,
}

/// What a page says about itself, as it is there: any text, of up to some kilobytes each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub title: Option<String>,
    pub description: Option<String>,
    /// The name of the server that sent it, as its address has it: the last one, after every redirect. A number is
    /// written as the system connects to it, and one of IPv6 in brackets. What the page calls itself is not read:
    /// any page can take the name of another.
    pub host: String,
    /// The address of its picture, which is one more that a stranger has chosen.
    pub picture: Option<Url>,
}

impl Page {
    /// `None` if it is something else than a page.
    pub(crate) fn new(url: Url, kind: &str, markup: Vec<u8>) -> Option<Self> {
        let mut parts = kind.split(';').map(str::trim);
        let kind = parts.next()?.to_ascii_lowercase();
        if !matches!(kind.as_str(), "text/html" | "application/xhtml+xml") {
            return None;
        }
        let charset = parts.find_map(|part| {
            let (name, value) = part.split_once('=')?;
            let is_it = name.trim().eq_ignore_ascii_case("charset");
            is_it.then(|| value.trim().trim_matches('"').to_ascii_lowercase())
        });
        Some(Self {
            url,
            charset,
            markup,
        })
    }

    /// `None` if there is nothing in it to show: no title and no description.
    #[must_use]
    pub fn describe(&self) -> Option<Described> {
        let head = Head::read(&self.text()?);
        let owned = |found: Option<&str>| found.map(str::to_owned);
        let title = head.meta(&["og:title", "twitter:title"]);
        let title = title.or(head.title.as_deref());
        let title = title.filter(|title| !title.trim().is_empty());
        let description = head.meta(&["og:description", "twitter:description", "description"]);
        if title.is_none() && description.is_none() {
            return None;
        }
        let picture = head.meta(&[
            "og:image:secure_url",
            "og:image",
            "og:image:url",
            "twitter:image",
            "twitter:image:src",
        ]);
        Some(Described {
            title: owned(title),
            description: owned(description),
            host: self.host(),
            picture: picture.and_then(|address| self.url.join(address.trim()).ok()),
        })
    }

    fn host(&self) -> String {
        match self.url.host() {
            Some(Host::Domain(name)) => name.to_owned(),
            Some(Host::Ipv4(ip)) => ip.to_string(),
            Some(Host::Ipv6(ip)) => match unwrapped(ip.into()) {
                IpAddr::V4(ip) => ip.to_string(),
                IpAddr::V6(ip) => format!("[{ip}]"),
            },
            None => String::new(),
        }
    }

    /// The markup as text. Nearly every page is in UTF-8. Of the others only the old alphabet of Western Europe is
    /// read, which many pages are in without saying so. `None`: letters that would come out as something else.
    fn text(&self) -> Option<String> {
        const WESTERN: [&str; 5] = [
            "iso-8859-1",
            "iso8859-1",
            "latin1",
            "windows-1252",
            "us-ascii",
        ];
        // It may have been cut in the middle of a letter.
        let complete = match std::str::from_utf8(&self.markup) {
            Ok(text) => return Some(text.to_owned()),
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            Err(_) => 0,
        };
        if complete > 0 {
            let whole = self.markup.get(..complete)?;
            return std::str::from_utf8(whole).ok().map(str::to_owned);
        }
        let is_western = |name: &str| WESTERN.contains(&name);
        let said = self.charset.clone().or_else(|| self.charset_inside());
        if !said.is_none_or(|name| is_western(&name)) {
            return None;
        }
        Some(self.markup.iter().map(|byte| western(*byte)).collect())
    }

    /// `<meta charset="…">`, or the same in a `http-equiv`, which have to be at the beginning.
    fn charset_inside(&self) -> Option<String> {
        let start = self.markup.get(..1024).unwrap_or(&self.markup);
        let start = String::from_utf8_lossy(start).to_ascii_lowercase();
        let (_, after) = start.split_once("charset=")?;
        let after = after.trim_start_matches(['"', '\'']);
        let name = after.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')));
        name.into_iter().next().map(str::to_owned)
    }
}

/// A byte in Windows' alphabet for Western Europe, which is what browsers read for all of these names. All but 32
/// of its letters have the number that they have in Unicode.
fn western(byte: u8) -> char {
    const FROM_0X80: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let special = byte.checked_sub(0x80).map(usize::from);
    let special = special.and_then(|at| FROM_0X80.get(at));
    special.copied().unwrap_or_else(|| char::from(byte))
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
