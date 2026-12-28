//! What a page of the UI may put into a frame.
//!
//! It is one list: whatever has frames of its own adds the addresses of those to [`sources`], and nothing else can be
//! in one, not even another address of this server. Of two lists in one policy a browser keeps the first and drops
//! the other without a word, and of two policies it lets pass only what both allow. So there is one policy with
//! one list, made here, and nothing else gives a page of the UI one.

use axum::http::HeaderValue;
use zettel_doc::embeds::EmbedKind;

use crate::{Config, Embeds, sandbox};

/// Only the UI's own files run, connect or frame anything, with three exceptions:
///
/// - The browser may compile WebAssembly, for our own code that matches titles in the quick switcher.
///   `eval` and scripts written into the page stay forbidden.
/// - The editor and the components write some styles into the page.
/// - What is in [`sources`] can be in a frame.
const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' data: blob:; \
                      style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'none'; \
                      form-action 'self'; frame-ancestors 'none'; frame-src";

/// For answers that no browser shows.
pub(crate) const CLOSED: HeaderValue =
    HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'");

/// The addresses that may be in a frame: the page in which a block shows its HTML, always, and the paths of the
/// sites that a page can show something of. Never a whole site, and never `'self'`.
fn sources(config: &Config) -> Vec<String> {
    let mut sources = vec![sandbox::frame_source(&config.public_url)];
    match config.embeds {
        Embeds::On => sources.extend(EmbedKind::ALL.map(EmbedKind::source)),
        Embeds::Off => {}
    }
    sources
}

/// The policy of every page of the UI on this server.
pub(super) fn ui_policy(config: &Config) -> HeaderValue {
    let sources = sources(config).join(" ");
    // An address is always a header. If one were not, the UI would not start, which nobody can miss.
    HeaderValue::try_from(format!("{POLICY} {sources}")).unwrap_or(CLOSED)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn frames(embeds: Embeds) -> BTreeSet<String> {
        let config = Config {
            embeds,
            ..Config::for_tests()
        };
        let policy = ui_policy(&config);
        let directives = policy.to_str().unwrap().split("; ");
        let frames: Vec<&str> = directives
            .filter_map(|it| it.strip_prefix("frame-src "))
            .collect();
        assert_eq!(frames.len(), 1, "{policy:?}");
        frames[0].split(' ').map(str::to_owned).collect()
    }

    /// Of all examples there are frames below exactly the sources that the policy has beside our own page, each
    /// below one of them. Without embeds only that page is left.
    #[test]
    fn only_the_page_for_html_and_the_sites_of_the_list_can_be_in_a_frame() {
        let ours = "http://localhost:8080/sandbox/still".to_owned();
        let embeds = zettel_doc::embeds::embed_cases().cases.into_iter();
        let embeds: Vec<_> = embeds.filter_map(|case| case.embed).collect();
        let mut of_links: BTreeSet<String> = embeds.iter().map(|it| it.kind.source()).collect();
        assert!(of_links.insert(ours.clone()));
        assert_eq!(frames(Embeds::On), of_links);
        for embed in embeds {
            let allowing = of_links.iter().filter(|it| embed.frame.starts_with(*it));
            assert_eq!(allowing.count(), 1, "{}", embed.frame);
        }
        for source in frames(Embeds::On) {
            // One address each: never a whole site, never all of them, never this server as such.
            let path = url::Url::parse(&source).unwrap().path().len();
            let is_one = path > 1 && !source.contains('*') && !source.contains('\'');
            assert!(is_one, "{source}");
            assert!(source == ours || source.starts_with("https://"), "{source}");
        }
        assert_eq!(frames(Embeds::Off), [ours].into());
    }
}
