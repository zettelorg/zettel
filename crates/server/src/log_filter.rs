//! What the server writes into its log: `RUST_LOG`.

use std::ffi::OsString;

use anyhow::{Context as _, bail};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

use crate::config::text;

/// Libraries that write what they are given into the log, at any length. The one that speaks MCP has several lines for
/// every request, with whatever a client has sent, and a program could fill the disk: the server has a line of its own
/// for each call. The two that read HTML have one for each word of the notes that somebody imports, at `debug`.
const TALKATIVE: [&str; 3] = ["rmcp", "html5ever", "markup5ever"];

/// Every part of the server that writes into the log. `RUST_LOG` may name one without a level, and then has all that it
/// says.
const PARTS: [&str; 22] = [
    "zettel",
    "zettel_db",
    "zettel_mcp",
    "zettel_oidc",
    "zettel_server",
    "zettel_tools",
    "axum",
    "html5ever",
    "hyper_util",
    "log",
    "markup5ever",
    "measure_time",
    "reqwest",
    "rmcp",
    "rustls_platform_verifier",
    "sqlx",
    "tantivy",
    "tokio_tungstenite",
    "tower",
    "tower_http",
    "tungstenite",
    "y_octo",
];

/// What to log, from `RUST_LOG`: `info` when it is unset or empty. Nothing from the libraries that say too much,
/// unless one is named.
///
/// # Errors
///
/// Fails if a part of `RUST_LOG` is not a filter, or if it is a single word that means nothing, so that a typing error
/// does not silently log something else.
pub fn log_filter_from_env() -> anyhow::Result<EnvFilter> {
    log_filter(std::env::var_os("RUST_LOG"))
}

pub(crate) fn log_filter(raw: Option<OsString>) -> anyhow::Result<EnvFilter> {
    let given = text("RUST_LOG", raw)?.unwrap_or_else(|| "info".to_owned());
    // The library takes a space for a part of the word next to it.
    let mut parts: Vec<&str> = given.split(',').map(str::trim).collect();
    if !parts.iter().any(|part| is_level(part))
        && let Some(word) = parts.iter().find(|part| means_nothing(part))
    {
        bail!(
            "RUST_LOG={given:?}: {word:?} is neither error, warn, info, debug, trace or off, nor a part of the server. \
             A part has its level after it, such as info,zettel_db=debug"
        );
    }
    let off = TALKATIVE.map(|library| (library, format!("{library}=off")));
    let off = off.iter().filter(|(library, _)| !given.contains(library));
    parts.extend(off.map(|(_, off)| off.as_str()));
    let filter = EnvFilter::builder().parse(parts.join(","));
    filter.with_context(|| {
        format!("RUST_LOG={given:?} is not a log filter such as info,zettel_db=debug")
    })
}

fn is_level(part: &str) -> bool {
    !part.is_empty() && part.parse::<LevelFilter>().is_ok()
}

/// Whether this is a word alone that no part of the server begins with. It would be taken for the name of a part, and
/// the log would stay empty.
fn means_nothing(part: &str) -> bool {
    let is_word = !part.is_empty() && !part.contains(['=', '[']);
    let name = part.split(':').next().unwrap_or_default();
    is_word && !PARTS.iter().any(|known| known.starts_with(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(raw: Option<&str>) -> anyhow::Result<String> {
        log_filter(raw.map(OsString::from)).map(|filter| filter.to_string())
    }

    #[test]
    fn it_has_a_default_and_leaves_out_who_says_too_much() {
        for unset in [None, Some(""), Some(" ")] {
            let filter = filter(unset).unwrap();
            for library in TALKATIVE {
                let is_off = filter.contains(&format!("{library}=off"));
                assert!(is_off, "{unset:?}: {filter}");
            }
            assert!(filter.split(',').any(|part| part == "info"), "{filter}");
        }
        let set = filter(Some("warn,zettel_db=debug")).unwrap();
        assert!(
            set.contains("zettel_db=debug") && set.contains("rmcp=off"),
            "{set}"
        );
        let named = filter(Some("info,rmcp=debug")).unwrap();
        assert!(
            named.contains("rmcp=debug") && !named.contains("rmcp=off"),
            "{named}"
        );
        assert_eq!(
            filter(Some(" info, zettel_db=debug\n")).unwrap(),
            filter(Some("info,zettel_db=debug")).unwrap()
        );
    }

    #[test]
    fn what_cannot_be_read_is_refused_and_shown_as_it_was_given() {
        for bad in [
            "zettel=loud",
            "warn,a=b=c",
            "inof",
            "zettel_srver",
            "inof,zettel_db=debug",
        ] {
            let error = format!("{:#}", filter(Some(bad)).unwrap_err());
            assert!(error.starts_with(&format!("RUST_LOG={bad:?}")), "{error}");
            assert!(!error.contains("=off"), "{error}");
        }
    }

    #[test]
    fn a_part_may_stand_alone_as_before() {
        for good in [
            "zettel_db",
            "sqlx::query",
            "INFO",
            "3",
            "off",
            "info,somebody",
            "[request]=info",
        ] {
            assert!(filter(Some(good)).is_ok(), "{good}");
        }
    }
}
