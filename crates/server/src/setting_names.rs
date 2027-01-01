//! The names of the settings, to tell somebody who has misspelled one.

use std::collections::BTreeSet;
use std::ffi::OsString;

use zettel_find::{Errors, FirstLetter, Speller, WordEnd};

/// How the variables of Zettel begin. Those of others are none of its business.
const OURS: &str = "ZETTEL_";

/// Every setting that begins so. `config_reference_tests.rs` compares it with what is read.
pub(crate) const SETTINGS: [&str; 32] = [
    "ZETTEL_AI",
    "ZETTEL_BIND",
    "ZETTEL_CACHE_DIR",
    "ZETTEL_EMBEDS",
    "ZETTEL_LINK_PREVIEWS",
    "ZETTEL_LINK_PREVIEWS_ALLOW",
    "ZETTEL_LINK_PREVIEWS_REFUSE",
    "ZETTEL_MCP",
    "ZETTEL_MEANING",
    "ZETTEL_MEANING_MODEL",
    "ZETTEL_MEMORY",
    "ZETTEL_NEW_WORKSPACES",
    "ZETTEL_OIDC_ADMIN_GROUP",
    "ZETTEL_OIDC_AUTO_REDIRECT",
    "ZETTEL_OIDC_CLIENT_ID",
    "ZETTEL_OIDC_CLIENT_SECRET",
    "ZETTEL_OIDC_CLIENT_SECRET_FILE",
    "ZETTEL_OIDC_GROUPS",
    "ZETTEL_OIDC_ISSUER",
    "ZETTEL_OIDC_NAME",
    "ZETTEL_OIDC_NEW_ACCOUNTS",
    "ZETTEL_OIDC_SCOPES",
    "ZETTEL_OIDC_SESSION_DAYS",
    "ZETTEL_OIDC_WORKSPACES",
    "ZETTEL_PASSWORD_SIGN_IN",
    "ZETTEL_PUBLIC_LINKS",
    "ZETTEL_PUBLIC_URL",
    "ZETTEL_SECRET_KEY",
    "ZETTEL_SECRET_KEY_BEFORE",
    "ZETTEL_SECRET_KEY_BEFORE_FILE",
    "ZETTEL_SECRET_KEY_FILE",
    "ZETTEL_TRUSTED_PROXIES",
];

/// What `compose.yaml` reads from the file `.env`, all of which the server gets as well.
pub(crate) const OF_COMPOSE: [&str; 3] = ["ZETTEL_IMAGE", "ZETTEL_LISTEN", "ZETTEL_MEMORY_LIMIT"];

/// A sentence for each variable that looks like a setting and is none. An empty one counts as unset.
pub(crate) fn unknown(variables: impl Iterator<Item = (OsString, OsString)>) -> Vec<String> {
    let names: BTreeSet<String> = variables
        .filter(|(_, value)| !value.is_empty())
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.starts_with(OURS))
        .collect();
    let unknown = names
        .iter()
        .filter(|name| !known().any(|known| known == name.as_str()))
        .filter(|name| !is_of_kubernetes(name, &names));
    unknown.map(|name| warning(name)).collect()
}

fn known() -> impl Iterator<Item = &'static str> {
    SETTINGS.into_iter().chain(OF_COMPOSE)
}

fn warning(name: &str) -> String {
    let hint = match nearest(name) {
        Some(known) => format!("Did you mean {known}?"),
        None => "docs/configuration.md has all of them".to_owned(),
    };
    format!("{name} is not a setting of Zettel and does nothing. {hint}")
}

/// The name with the fewest typing errors between the two, and no more than two.
fn nearest(name: &str) -> Option<&'static str> {
    let mut speller = Speller::new(name, Errors::Two, WordEnd::Whole, FirstLetter::Same);
    let close = known().filter_map(|known| Some((speller.errors(known)?, known)));
    close.min().map(|(_, known)| known)
}

/// Kubernetes makes variables such as `ZETTEL_SERVICE_HOST` and `ZETTEL_PORT_8080_TCP` for each Service, here for one
/// that is called `zettel`, unless the pod says `enableServiceLinks: false`. Nobody has written them.
fn is_of_kubernetes(name: &str, all: &BTreeSet<String>) -> bool {
    let services = all.iter().filter_map(|it| it.strip_suffix("_SERVICE_HOST"));
    let mut rests = services.filter_map(|service| name.strip_prefix(service));
    rests.any(|rest| rest.starts_with("_SERVICE_") || rest.starts_with("_PORT"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(names: &[&str]) -> Vec<String> {
        unknown(names.iter().map(|name| ((*name).into(), "x".into())))
    }

    #[test]
    fn a_misspelled_name_is_told_with_the_one_that_was_meant() {
        for (wrong, meant) in [
            ("ZETTEL_PUBLC_URL", "ZETTEL_PUBLIC_URL"),
            ("ZETTEL_TRUSTED_PROXY", "docs/configuration.md"),
            ("ZETTEL_OIDC_GROUP", "ZETTEL_OIDC_GROUPS"),
            ("ZETTEL_MEMORY_LIMTI", "ZETTEL_MEMORY_LIMIT"),
            ("ZETTEL_LOG", "docs/configuration.md"),
            ("ZETTEL_PORT", "docs/configuration.md"),
        ] {
            let [said] = &told(&[wrong])[..] else {
                panic!("{wrong}");
            };
            assert!(said.starts_with(wrong) && said.contains(meant), "{said}");
        }
    }

    #[test]
    fn nothing_is_said_of_what_is_known_or_not_ours() {
        for names in [
            &SETTINGS[..],
            &OF_COMPOSE,
            &["DATABASE_URL", "HOME", "ZETTELKASTEN"],
        ] {
            assert_eq!(told(names), [""; 0]);
        }
        assert_eq!(
            unknown([("ZETTEL_X".into(), "".into())].into_iter()),
            [""; 0]
        );
    }

    #[test]
    fn what_kubernetes_makes_for_a_service_is_not_a_mistake() {
        let made = [
            "ZETTEL_SERVICE_HOST",
            "ZETTEL_SERVICE_PORT",
            "ZETTEL_SERVICE_PORT_HTTP",
            "ZETTEL_PORT",
            "ZETTEL_PORT_8080_TCP_ADDR",
            "ZETTEL_DB_RW_SERVICE_HOST",
            "ZETTEL_DB_RW_PORT_5432_TCP",
        ];
        assert_eq!(told(&made), [""; 0]);
        assert_eq!(told(&[&made[..], &["ZETTEL_MPC"]].concat()).len(), 1);
    }
}
