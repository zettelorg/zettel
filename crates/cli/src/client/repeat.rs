//! Whether a request may arrive twice.

use reqwest::Method;
use zettel_api::ChangeKey;
use zettel_ops::{Effect, Operation};

/// Whether the same request can be sent again when nobody knows what became of it.
///
/// It is made once for a request and goes with it, however often that is sent. So a change that is sent again has
/// the key that it had, and the server makes it once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Repeat {
    /// It only reads.
    Reads,
    /// It changes something, and the server says so if it was done before under this key.
    Named(ChangeKey),
    /// It changes something, and nobody can say whether it was done.
    Never(ChangeKey),
}

/// Changes that the server does twice if they arrive twice, or of which it does not say that they were done: whoever
/// asks for one is known only afterwards, or there is no transaction. The document does not have them. They are in two
/// lists of the tests in `crates/server/tests/http/sweep`, where the reasons are, and a test compares.
const NOT_TOLD: [&str; 11] = [
    "start_session",
    "end_current_session",
    "drop_connection",
    "confirm_connection",
    "start_sso_sign_in",
    "answer_app_sign_in",
    "claim_app_session",
    "record_page_visit",
    "start_assistant_check",
    "start_meaning_trial",
    "cancel_text_help",
];

impl Repeat {
    pub(crate) fn of(operation: &Operation) -> Self {
        match operation.effect {
            Effect::Read => Self::Reads,
            Effect::Add | Effect::Change | Effect::Share | Effect::Destroy
                if NOT_TOLD.contains(&operation.id.as_str()) =>
            {
                Self::Never(ChangeKey::generate())
            }
            Effect::Add | Effect::Change | Effect::Share | Effect::Destroy => {
                Self::Named(ChangeKey::generate())
            }
        }
    }

    /// For a route that is not in the document: it may be one of those that do not say so.
    pub(crate) fn of_unknown(method: &Method) -> Self {
        if *method == Method::GET {
            Self::Reads
        } else {
            Self::Never(ChangeKey::generate())
        }
    }

    /// For a call of a tool. What it calls takes a token, and everything that does and changes something says so.
    pub(crate) fn of_tool() -> Self {
        Self::Named(ChangeKey::generate())
    }

    pub(super) fn key(self) -> Option<ChangeKey> {
        match self {
            Self::Reads => None,
            Self::Named(key) | Self::Never(key) => Some(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use zettel_ops::TokenNeed;

    use super::*;
    use crate::document;

    /// What the server is tried with. Every route is sent twice there, but for those that do not succeed in that
    /// world.
    const TWICE: &str = include_str!("../../../server/tests/http/sweep/once.rs");
    const SWEEP: &str = include_str!("../../../server/tests/http/sweep/mod.rs");

    /// Those of [`SWEEP`] that do not succeed there and store their key all the same: whoever asks is known, or is
    /// found by their link (`crates/db/src/sso`, `crates/server/tests/http/http_rules/once.rs`).
    const STORED: [&str; 5] = [
        "POST /api/setup",
        "DELETE /api/me/sign-in/{provider}",
        "POST /api/admin/sso/rules",
        "POST /api/admin/sso/scim/secret",
        "POST /api/admin/sso/scim/held",
    ];

    /// The routes in a list of the server, as `METHOD /path`.
    fn listed(source: &str, name: &str) -> BTreeSet<String> {
        let (_, list) = source.split_once(&format!("const {name}:")).unwrap();
        let (list, _) = list.split_once("\n];").unwrap();
        let lines = list
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"));
        let words = lines.flat_map(|line| line.split('"').skip(1).step_by(2));
        words.map(str::to_owned).collect()
    }

    /// A route that is new in one of their lists has to be decided about here.
    fn not_told() -> BTreeSet<String> {
        let mut elsewhere = listed(SWEEP, "SUCCEEDS_ELSEWHERE");
        for stored in STORED {
            assert!(elsewhere.remove(stored), "{stored}");
        }
        elsewhere.retain(|route| !route.starts_with("GET "));
        elsewhere.extend(listed(TWICE, "NOT_TOLD"));
        elsewhere
    }

    #[test]
    fn the_changes_that_are_not_sent_again_are_those_of_the_server() {
        let catalog = document::catalog().unwrap();
        let ours = NOT_TOLD.map(|id| {
            let operation = catalog.find(id).unwrap();
            assert!(matches!(Repeat::of(operation), Repeat::Never(_)), "{id}");
            // Or a tool could be one: see `of_tool`.
            let takes_no_token = [TokenNeed::NotAsked, TokenNeed::Refused];
            assert!(takes_no_token.contains(&operation.token), "{id}");
            format!("{} {}", operation.method, operation.path.as_str())
        });
        assert_eq!(BTreeSet::from(ours), not_told());
    }

    #[test]
    fn a_search_reads_although_it_is_a_post() {
        let catalog = document::catalog().unwrap();
        let of = |id: &str| Repeat::of(catalog.find(id).unwrap());
        assert_eq!(of("search_pages"), Repeat::Reads);
        assert_eq!(of("list_groups"), Repeat::Reads);
        assert!(matches!(of("create_page"), Repeat::Named(_)));
        assert_ne!(of("create_page"), of("create_page"), "another change");
    }
}
