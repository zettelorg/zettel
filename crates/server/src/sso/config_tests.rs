use std::path::PathBuf;

use super::*;

const SECRET: &str = "hunter2 +/=é";

const PROVIDER_VARS: [(&str, &str); 4] = [
    (ISSUER, "https://auth.example.org/application/o/zettel/"),
    (CLIENT_ID, "zettel"),
    (CLIENT_SECRET, SECRET),
    (PUBLIC_URL, "https://notes.example.org"),
];

/// Reads the four variables above, with `changes`. An empty value unsets one.
fn read_with(changes: &[(&str, &str)]) -> anyhow::Result<(Option<SsoConfig>, PasswordSignIn)> {
    let var = |name: &str| {
        let mut all = changes.iter().chain(&PROVIDER_VARS);
        let found = all.find(|(known, _)| *known == name);
        let value = found.map(|(_, value)| (*value).to_owned());
        Ok(value.filter(|value| !value.is_empty()))
    };
    let public_url = var(PUBLIC_URL)?
        .map(|url| PublicUrl::parse(&url))
        .transpose()?;
    read(var, public_url.as_ref())
}

fn sso(changes: &[(&str, &str)]) -> SsoConfig {
    let (sso, _) = read_with(changes).unwrap();
    sso.expect("a provider")
}

/// The message, with all causes. It never holds the secret.
fn refusal(changes: &[(&str, &str)]) -> String {
    let error = format!("{:#}", read_with(changes).expect_err("it was accepted"));
    assert!(!error.contains("hunter2"), "{error}");
    error
}

/// Without a provider.
const NONE: [(&str, &str); 3] = [(ISSUER, ""), (CLIENT_ID, ""), (CLIENT_SECRET, "")];

fn without_issuer(more: (&'static str, &'static str)) -> Vec<(&'static str, &'static str)> {
    [more].into_iter().chain(NONE).collect()
}

#[test]
fn without_an_issuer_there_is_no_single_sign_on() {
    let (sso, policy) = read_with(&NONE).unwrap();
    assert!(sso.is_none());
    assert_eq!(policy, PasswordSignIn::Everyone);
}

#[test]
fn a_provider_needs_three_things_and_the_rest_has_defaults() {
    let (config, policy) = read_with(&[]).unwrap();
    let config = config.unwrap();
    assert_eq!(policy, PasswordSignIn::Everyone);
    assert_eq!(
        config.issuer,
        "https://auth.example.org/application/o/zettel/"
    );
    assert_eq!(config.client_id, "zettel");
    assert_eq!(config.name.as_str(), "single sign-on");
    assert_eq!(config.new_accounts, NewAccounts::Invited);
    assert_eq!(config.admin_group, None);
    assert_eq!(config.workspaces, []);
    assert_eq!(config.groups, []);
    assert_eq!(config.session_days, 7);
    assert_eq!(config.auto_redirect, AutoRedirect::Off);

    let config = sso(&[
        (NAME, "authentik"),
        (SCOPES, "openid email groups"),
        (NEW_ACCOUNTS, "anyone"),
        (ADMIN_GROUP, "zettel admins"),
        (SESSION_DAYS, "180"),
        (AUTO_REDIRECT, "on"),
        (WORKSPACES, "family=home:member:follow"),
        (GROUPS, "parents=home:Parents"),
    ]);
    assert_eq!((config.workspaces.len(), config.groups.len()), (1, 1));
    assert_eq!(config.name.as_str(), "authentik");
    assert_eq!(config.new_accounts, NewAccounts::Anyone);
    assert_eq!(config.admin_group.as_deref(), Some("zettel admins"));
    assert_eq!(config.session_days, 180);
    assert_eq!(config.auto_redirect, AutoRedirect::On);
}

#[test]
fn white_space_around_what_is_compared_does_not_count() {
    let config = sso(&[
        (ISSUER, " https://auth.example.org/\n"),
        (CLIENT_ID, "zettel "),
        (ADMIN_GROUP, "\tzettel admins "),
    ]);
    let provider = config.provider();
    assert_eq!(provider.issuer, "https://auth.example.org/");
    assert_eq!(provider.admin_group, Some("zettel admins"));
    assert_eq!(config.client_id, "zettel");
}

/// Each names the variable to change.
#[test]
fn a_value_that_cannot_work_stops_the_server_and_is_named() {
    for (name, bad) in [
        (ISSUER, "auth.example.org"),
        (ISSUER, "http://auth.example.org/"),
        (ISSUER, "http://192.168.1.5/"),
        (ISSUER, "https://auth.example.org/a b/"),
        (ISSUER, "https://auth.exam\nple.org/"),
        (ISSUER, "https://ana:hunter2@auth.example.org/"),
        (CLIENT_ID, ""),
        (CLIENT_SECRET, ""),
        (NAME, "\u{200b}"),
        (NAME, "a name that is longer than the forty that fit"),
        (SCOPES, "profile email"),
        (NEW_ACCOUNTS, "everyone"),
        (WORKSPACES, "family"),
        (WORKSPACES, "family=smith-family"),
        (WORKSPACES, "family=smith-family:owner"),
        (WORKSPACES, "family=Smith Family:member"),
        (WORKSPACES, "=smith-family:member"),
        (WORKSPACES, "a=b:member c=d:member"),
        (GROUPS, "parents=home"),
        (SESSION_DAYS, "0"),
        (SESSION_DAYS, "181"),
        (SESSION_DAYS, "-1"),
        (SESSION_DAYS, "7 days"),
        (AUTO_REDIRECT, "yes"),
        (PASSWORD_SIGN_IN, "nobody"),
        (PASSWORD_SIGN_IN, "off"),
        (PUBLIC_URL, ""),
        (PUBLIC_URL, "http://192.168.1.5"),
    ] {
        let error = refusal(&[(name, bad)]);
        assert!(error.contains(name), "{name}={bad:?}: {error}");
    }
}

#[test]
fn a_setting_without_the_issuer_stops_the_server() {
    for name in NEED_THE_ISSUER {
        let error = refusal(&without_issuer((name, "hunter2")));
        assert!(error.contains(name) && error.contains(ISSUER), "{error}");
    }
    let error = refusal(&without_issuer((PASSWORD_SIGN_IN, "admins")));
    assert!(
        error.contains(PASSWORD_SIGN_IN) && error.contains(ISSUER),
        "{error}"
    );
    let (_, policy) = read_with(&[(PASSWORD_SIGN_IN, "admins")]).unwrap();
    assert_eq!(policy, PasswordSignIn::Admins);
}

/// Codes and the session cookie travel to this address, so anyone on the way could take them.
#[test]
fn sign_in_codes_never_cross_the_network_unprotected() {
    for good in [
        "https://notes.example.org",
        "http://localhost:5173",
        "http://127.0.0.1:8080",
        "http://[::1]:8080",
    ] {
        assert!(read_with(&[(PUBLIC_URL, good)]).is_ok(), "{good}");
    }
    assert_eq!(
        refusal(&[(PUBLIC_URL, "http://192.168.1.5")]),
        "ZETTEL_OIDC_ISSUER is set, but ZETTEL_PUBLIC_URL is http://192.168.1.5. Single sign-on \
         needs https, because sign-in codes would cross the network unprotected. Put Zettel \
         behind HTTPS, or unset ZETTEL_OIDC_ISSUER."
    );
    for bad in ["http://notes.example.org", "http://localhost.example.org"] {
        assert!(
            refusal(&[(PUBLIC_URL, bad)]).contains("needs https"),
            "{bad}"
        );
    }
    // Without a provider, plain HTTP is allowed as before.
    assert!(read_with(&without_issuer((PUBLIC_URL, "http://192.168.1.5"))).is_ok());
}

/// A file with the secret, removed at the end.
struct SecretFile(PathBuf);

impl SecretFile {
    fn new(test: &str, content: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("zettel-{test}-{}", std::process::id()));
        std::fs::write(&path, content).unwrap();
        Self(path)
    }

    fn vars(&self) -> [(&'static str, &str); 2] {
        [
            (CLIENT_SECRET, ""),
            (CLIENT_SECRET_FILE, self.0.to_str().unwrap()),
        ]
    }
}

impl Drop for SecretFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn the_secret_may_be_in_a_file_and_loses_one_line_break() {
    for (content, secret) in [
        ("hunter2", "hunter2"),
        ("hunter2\n", "hunter2"),
        ("hunter2\r\n", "hunter2"),
        ("hunter2\n\n", "hunter2\n"),
        (" hunter2 ", " hunter2 "),
    ] {
        let file = SecretFile::new("secret", content.as_bytes());
        assert_eq!(
            client_secret(None, Some(file.0.to_str().unwrap().to_owned())).unwrap(),
            secret,
            "{content:?}"
        );
        sso(&file.vars());
    }
    for content in [&b""[..], b"\n", b" \r\n", b"hunter2\xff"] {
        let file = SecretFile::new("unusable", content);
        assert!(refusal(&file.vars()).contains(CLIENT_SECRET_FILE));
    }
}

/// `Settings` hides the secret, so this asks the function that it comes from.
#[test]
fn the_secret_in_the_variable_loses_one_line_break_too() {
    for (given, secret) in [
        ("hunter2", "hunter2"),
        ("hunter2\n", "hunter2"),
        ("hunter2\r\n", "hunter2"),
        ("hunter2\n\n", "hunter2\n"),
        (" hunter2 ", " hunter2 "),
    ] {
        let read = client_secret(Some(given.to_owned()), None).unwrap();
        assert_eq!(read, secret, "{given:?}");
    }
}

#[test]
fn there_is_exactly_one_secret_and_a_wrong_path_is_not_repeated() {
    let both = refusal(&[(CLIENT_SECRET_FILE, "/run/secrets/oidc")]);
    assert!(both.contains("not both"), "{both}");
    let mixed_up = refusal(&[(CLIENT_SECRET, ""), (CLIENT_SECRET_FILE, "hunter2")]);
    assert!(mixed_up.contains(CLIENT_SECRET_FILE), "{mixed_up}");
}

#[test]
fn the_secret_is_never_shown() {
    let shown = format!("{:?}", sso(&[]));
    assert!(shown.contains("auth.example.org"), "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");
}
