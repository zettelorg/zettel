//! What a page of the UI may put into a frame.
//!
//! It is one list: whatever has frames of its own adds the addresses of those to [`sources`], and nothing else can be
//! in one, not even another address of this server.

use axum::http::HeaderValue;
use zettel_doc::embeds::EmbedKind;

use crate::{Config, Embeds};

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

/// The addresses that may be in a frame.
fn sources(config: &Config) -> Vec<&'static str> {
    match config.embeds {
        Embeds::On => EmbedKind::ALL.map(EmbedKind::origin).into(),
        Embeds::Off => Vec::new(),
    }
}

/// The policy of every page of the UI on this server.
pub(super) fn ui_policy(config: &Config) -> HeaderValue {
    let sources = sources(config);
    let sources = if sources.is_empty() {
        "'none'".to_owned()
    } else {
        sources.join(" ")
    };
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

    /// Of all examples there are frames to exactly the origins that the policy has.
    #[test]
    fn only_the_sites_of_the_list_can_be_in_a_frame() {
        let cases = zettel_doc::embeds::embed_cases().cases.into_iter();
        let of_links: BTreeSet<String> = cases
            .filter_map(|case| Some(url::Url::parse(&case.embed?.frame).unwrap()))
            .map(|frame| frame.origin().ascii_serialization())
            .collect();
        assert_eq!(frames(Embeds::On), of_links);
        for source in frames(Embeds::On) {
            let is_one = source.starts_with("https://") && !source.contains('*');
            assert!(is_one, "{source}");
        }
        assert_eq!(frames(Embeds::Off), ["'none'".to_owned()].into());
    }
}
