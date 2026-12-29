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

wire_text! {
    /// A link to somewhere else on the web: a [`LinkHref`] that begins with `http://` or `https://`. Only such a
    /// link has a preview, and whatever fetches something for a link takes this and no other address.
    #[derive(Debug, PartialOrd, Ord)]
    WebLink {
        what: "web address",
        rule: "characters without spaces, starting with http:// or https://",
        format: "web-address",
        chars: 1..=2048,
        normalize: |raw| raw,
        accept: is_on_the_web,
        read: as_str,
        typescript: (type = "string"),
    }
}

impl From<WebLink> for LinkHref {
    fn from(link: WebLink) -> Self {
        Self(link.0)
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

    /// The same as a link on the web, if it is one.
    #[must_use]
    pub fn web(&self) -> Option<WebLink> {
        is_on_the_web(&self.0).then(|| WebLink(self.0.clone()))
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

/// A scheme, and what comes after its colon, of an address without white space and the like.
fn parts(address: &str) -> Option<(String, &str)> {
    let is_odd = |c: char| c.is_whitespace() || is_forbidden(c);
    let (scheme, rest) = address.split_once(':')?;
    (!address.chars().any(is_odd)).then(|| (scheme.to_ascii_lowercase(), rest))
}

/// Whether `rest` is what follows `http:` or `https:` in an address with a host.
///
/// Browsers also take `https:host` and `https:\\host`. With one form, what is checked is what opens.
fn names_a_host(rest: &str) -> bool {
    let host = rest.strip_prefix("//");
    host.is_some_and(|host| !host.is_empty() && !host.starts_with(['/', '\\', '?', '#']))
}

/// The one place that says what a link on the web is.
fn is_on_the_web(address: &str) -> bool {
    parts(address).is_some_and(|(scheme, rest)| {
        matches!(scheme.as_str(), "http" | "https") && names_a_host(rest)
    })
}

fn is_allowed(address: &str) -> bool {
    let Some((scheme, rest)) = parts(address) else {
        return false;
    };
    match scheme.as_str() {
        "http" | "https" => names_a_host(rest),
        "mailto" | "tel" => !rest.is_empty(),
        "zettel" => [PAGE, FILE]
            .iter()
            .any(|prefix| id_after(prefix, address).is_some()),
        _ => false,
    }
}

/// An address, whether a link may have it, and whether it is then one on the web.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HrefCase {
    pub address: String,
    pub allowed: bool,
    pub web: bool,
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
    let case = |allowed| {
        move |address: String| HrefCase {
            web: WebLink::try_from(address.clone()).is_ok(),
            address,
            allowed,
        }
    };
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
        for HrefCase {
            address, allowed, ..
        } in href_cases()
        {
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

    /// Of all that a link may have as its address, the ones on the web are those with `http` or `https`.
    #[test]
    fn a_link_on_the_web_is_one_with_http_or_https() {
        for HrefCase {
            address,
            allowed,
            web: told,
        } in href_cases()
        {
            let scheme = address.split(':').next().unwrap_or_default();
            let is_web = allowed && ["http", "https"].contains(&scheme.to_lowercase().as_str());
            assert_eq!(told, is_web, "{address:?}");
            let href = LinkHref::parse(&address).ok();
            let web = href.as_ref().and_then(LinkHref::web);
            assert_eq!(web.is_some(), is_web, "{address:?}");
            assert_eq!(WebLink::try_from(address.clone()).ok(), web, "{address:?}");
            if let Some(web) = web {
                assert_eq!(href, Some(LinkHref::from(web)));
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
