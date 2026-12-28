//! Addresses that a link may have. Everything that puts a link into a page, or reads one from it,
//! goes through [`LinkHref`].

use serde::Serialize;
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use crate::newtypes::is_forbidden;
use crate::text::{TextError, wire_text};
use crate::{FileId, PageId};

const PAGE: &str = "zettel:page/";
const FILE: &str = "zettel:file/";

wire_text! {
    /// Where a link leads: `http://…`, `https://…`, `mailto:…`, `tel:…`, or a page or a file of this
    /// server, `zettel:page/<id>` and `zettel:file/<id>`. No other address is accepted, since some
    /// run code (`javascript:`) or open a program. Neither is white space, a control character or a
    /// text direction override.
    #[derive(Debug, PartialOrd, Ord)]
    LinkHref {
        what: "link address",
        rule: "characters without spaces, starting with http://, https://, mailto: or tel:, or \
               naming a page or a file as zettel:page/<id> or zettel:file/<id>",
        format: "link-address",
        chars: 1..=2048,
        normalize: |raw| raw,
        accept: is_allowed,
        read: as_str,
        typescript: (type = "string"),
    }
}

/// Where a [`LinkHref`] leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkTarget<'a> {
    /// Somewhere else: the whole address.
    Web(&'a str),
    Page(PageId),
    File(FileId),
}

impl LinkHref {
    /// # Errors
    ///
    /// When the address is too long or not one that a link may have.
    pub fn parse(address: &str) -> Result<Self, TextError> {
        // Not copied first: an address from outside can be megabytes long.
        let start = address
            .char_indices()
            .nth(Self::MAX_CHARS + 1)
            .map_or(address, |(end, _)| address.get(..end).unwrap_or(address));
        Self::try_from(start.to_owned())
    }

    #[must_use]
    pub fn page(id: PageId) -> Self {
        Self(format!("{PAGE}{}", id.0))
    }

    #[must_use]
    pub fn file(id: FileId) -> Self {
        Self(format!("{FILE}{}", id.0))
    }

    #[must_use]
    pub fn target(&self) -> LinkTarget<'_> {
        let page = id_after(PAGE, &self.0).map(|id| LinkTarget::Page(PageId(id)));
        let file = || id_after(FILE, &self.0).map(|id| LinkTarget::File(FileId(id)));
        page.or_else(file).unwrap_or(LinkTarget::Web(&self.0))
    }
}

/// The id in `address` if it is `prefix` and an id, in the one form ids have.
fn id_after(prefix: &str, address: &str) -> Option<Uuid> {
    let id = address.strip_prefix(prefix)?;
    (id.len() == Hyphenated::LENGTH)
        .then(|| Uuid::try_parse(id).ok())
        .flatten()
}

fn is_allowed(address: &str) -> bool {
    if address
        .chars()
        .any(|c| c.is_whitespace() || is_forbidden(c))
    {
        return false;
    }
    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        // Browsers also take `https:host` and `https:\\host`. With one form, what is checked is
        // what opens.
        "http" | "https" => rest
            .strip_prefix("//")
            .is_some_and(|host| !host.is_empty() && !host.starts_with(['/', '\\', '?', '#'])),
        "mailto" | "tel" => !rest.is_empty(),
        "zettel" => [PAGE, FILE]
            .iter()
            .any(|prefix| id_after(prefix, address).is_some()),
        _ => false,
    }
}

/// An address, and whether a link may have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HrefCase {
    pub address: String,
    pub allowed: bool,
}

/// The rule in examples. The UI checks its own copy of the rule against the same list.
#[must_use]
pub fn href_cases() -> Vec<HrefCase> {
    const ALLOWED: [&str; 17] = [
        "http://example.org",
        "https://example.org/a/b?c=d&e=f#g",
        "HTTPS://EXAMPLE.ORG",
        "https://user@example.org:8443/",
        "https://[::1]:8080/",
        "http://192.168.1.20",
        "https://例え.jp/パス",
        "https://example.org/a_(b)",
        "https://example.org/<b>\"'`|\\",
        "https://example.org/javascript:alert(1)",
        "mailto:ana@example.org",
        "mailto:ana@example.org?subject=Hi%20there",
        "tel:+31201234567",
        "zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
        "zettel:page/0190B2F0-7C3A-7E4B-9A51-0242AC120002",
        "zettel:file/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
        "zettel:file/00000000-0000-0000-0000-000000000000",
    ];
    const REFUSED: [&str; 41] = [
        "",
        " ",
        "example.org",
        "/pages/1",
        "//example.org",
        "#top",
        "?q",
        ":",
        "http",
        "http:",
        "http:/",
        "http://",
        "https:///path",
        "https://?q",
        "https://#top",
        "https:example.org",
        "https:\\\\example.org",
        "https://\\example.org",
        " https://example.org",
        "https://example.org ",
        "https://example.org/a b",
        "https://example.org/\u{a0}",
        "https://example.org/\u{202e}gpj.exe",
        "https://example.org/\0",
        "mailto:",
        "tel:",
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "java\nscript:alert(1)",
        "java\tscript:alert(1)",
        "\u{1}javascript:alert(1)",
        "javascript&colon;alert(1)",
        "vbscript:msgbox(1)",
        "data:text/html,<script>alert(1)</script>",
        "blob:https://example.org/1",
        "file:///etc/passwd",
        "ftp://example.org",
        "zettel:page/",
        "zettel:page/0190b2f07c3a7e4b9a510242ac120002",
        "Zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
        "zettel:user/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
    ];
    let of_length = |chars: usize| format!("{:é<chars$}", "https://example.org/");
    let case = |allowed| move |address| HrefCase { address, allowed };
    let allowed = ALLOWED.into_iter().map(str::to_owned);
    let refused = REFUSED.into_iter().map(str::to_owned);
    allowed
        .chain([of_length(LinkHref::MAX_CHARS)])
        .map(case(true))
        .chain(
            refused
                .chain([of_length(LinkHref::MAX_CHARS + 1)])
                .map(case(false)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_the_listed_addresses_are_allowed() {
        for HrefCase { address, allowed } in href_cases() {
            let parsed = LinkHref::parse(&address);
            assert_eq!(parsed.is_ok(), allowed, "{address:?}");
            let json = serde_json::to_value(&address).unwrap();
            let read = serde_json::from_value::<LinkHref>(json);
            assert_eq!(read.ok(), parsed.clone().ok(), "{address:?}");
            if let Ok(href) = parsed {
                assert_eq!(href.as_str(), address);
            }
        }
    }

    #[test]
    fn a_very_long_address_is_refused_with_the_rule() {
        let error = LinkHref::parse(&"é".repeat(1 << 20)).unwrap_err();
        assert!(error.to_string().contains("1 to 2048"), "{error}");
    }

    #[test]
    fn an_address_of_ours_gives_its_id() {
        let (page, file) = (PageId::generate(), FileId::generate());
        assert_eq!(LinkHref::page(page).target(), LinkTarget::Page(page));
        assert_eq!(LinkHref::file(file).target(), LinkTarget::File(file));
        let upper = format!("zettel:page/{}", page.0.to_string().to_uppercase());
        let upper = LinkHref::parse(&upper).unwrap();
        assert_eq!(upper.target(), LinkTarget::Page(page));
        for own in [LinkHref::page(page), LinkHref::file(file)] {
            assert_eq!(LinkHref::parse(own.as_str()), Ok(own));
        }
        let web = LinkHref::parse("mailto:ana@example.org").unwrap();
        assert_eq!(web.target(), LinkTarget::Web("mailto:ana@example.org"));
    }
}
