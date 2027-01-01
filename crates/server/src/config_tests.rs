use super::*;

const DATABASE: (&str, &str) = ("DATABASE_URL", "postgres://zettel:hunter2@db/zettel");

fn read(vars: &[(&str, &str)]) -> anyhow::Result<Config> {
    Config::read(|name| {
        let (_, value) = vars.iter().find(|(known, _)| *known == name)?;
        Some(OsString::from(value))
    })
}

#[test]
fn only_the_database_url_is_required() {
    let config = read(&[DATABASE]).unwrap();
    assert_eq!(config.bind.to_string(), "127.0.0.1:8080");
    assert_eq!(config.public_url.origin(), "http://127.0.0.1:8080");
    assert!(config.trusted_proxies.is_empty());
    assert_eq!(config.database_url.expose(), DATABASE.1);
    let empty = [DATABASE, ("ZETTEL_BIND", ""), ("ZETTEL_PUBLIC_URL", " ")];
    assert_eq!(read(&empty).unwrap().bind, config.bind);

    let missing = read(&[]).unwrap_err().to_string();
    assert!(missing.contains("DATABASE_URL must be set"), "{missing}");
}

#[test]
fn ai_clients_can_connect_unless_that_is_turned_off() {
    for (raw, expected) in [
        ("", Mcp::On),
        ("on", Mcp::On),
        ("off", Mcp::Off),
        // What YAML makes of these two without quotes.
        ("true", Mcp::On),
        ("false", Mcp::Off),
    ] {
        assert_eq!(
            read(&[DATABASE, ("ZETTEL_MCP", raw)]).unwrap().mcp,
            expected
        );
    }
    for bad in ["no", "Off", "0"] {
        let error = read(&[DATABASE, ("ZETTEL_MCP", bad)]).unwrap_err();
        assert!(error.to_string().contains("ZETTEL_MCP"), "{error}");
    }
}

#[test]
fn one_switch_turns_ai_off_and_says_nothing_else() {
    for (raw, expected) in [
        ("", Ai::On),
        ("on", Ai::On),
        ("off", Ai::Off),
        ("false", Ai::Off),
    ] {
        let config = read(&[DATABASE, ("ZETTEL_AI", raw)]).unwrap();
        // The router holds AI clients to both.
        assert_eq!((config.ai, config.mcp), (expected, Mcp::On));
    }
    let error = read(&[DATABASE, ("ZETTEL_AI", "never")]).unwrap_err();
    assert!(error.to_string().contains("ZETTEL_AI"), "{error}");
}

#[test]
fn everybody_makes_workspaces_unless_that_is_for_admins() {
    for (raw, expected) in [
        ("", WorkspaceMakers::Anyone),
        ("anyone", WorkspaceMakers::Anyone),
        ("admins", WorkspaceMakers::Admins),
    ] {
        let config = read(&[DATABASE, ("ZETTEL_NEW_WORKSPACES", raw)]).unwrap();
        assert_eq!(config.new_workspaces, expected);
    }
    for bad in ["admin", "Admins", "nobody", "0"] {
        let error = read(&[DATABASE, ("ZETTEL_NEW_WORKSPACES", bad)]).unwrap_err();
        let error = error.to_string();
        assert!(error.contains("must be anyone or admins"), "{error}");
    }
}

#[test]
fn there_are_public_links_unless_they_are_turned_off() {
    for (raw, expected) in [
        ("", PublicLinks::On),
        ("on", PublicLinks::On),
        ("off", PublicLinks::Off),
        ("true", PublicLinks::On),
        ("false", PublicLinks::Off),
    ] {
        let config = read(&[DATABASE, ("ZETTEL_PUBLIC_LINKS", raw)]).unwrap();
        assert_eq!(config.public_links, expected);
    }
    for bad in ["no", "Off", "0"] {
        let error = read(&[DATABASE, ("ZETTEL_PUBLIC_LINKS", bad)]).unwrap_err();
        assert!(error.to_string().contains("ZETTEL_PUBLIC_LINKS"), "{error}");
    }
}

#[test]
fn the_cache_has_one_place_wherever_the_server_was_started() {
    let config = |raw| read(&[DATABASE, ("ZETTEL_CACHE_DIR", raw)]);
    assert_eq!(
        config("").unwrap().cache_dir,
        std::env::temp_dir().join("zettel")
    );
    assert_eq!(
        config("/var/cache/z").unwrap().cache_dir,
        PathBuf::from("/var/cache/z")
    );
    let error = config("cache").unwrap_err().to_string();
    assert!(error.contains("ZETTEL_CACHE_DIR"), "{error}");
}

/// The model runs here, and nothing leaves the server: whoever wants nothing of AI providers can have it all the same.
#[test]
fn search_by_meaning_has_nothing_to_do_with_the_switch_for_ai() {
    let on = ("ZETTEL_MEANING", "on");
    let model = ("ZETTEL_MEANING_MODEL", "/opt/model");
    let config = read(&[DATABASE, on, model, ("ZETTEL_AI", "off")]).unwrap();
    assert_eq!((config.meaning, config.ai), (ByMeaning::On, Ai::Off));
    assert_eq!(config.meaning_model, Some(PathBuf::from("/opt/model")));
    assert_eq!(read(&[DATABASE]).unwrap().meaning, ByMeaning::WherePossible);
}

#[cfg(unix)]
#[test]
fn a_variable_that_is_not_unicode_is_named_and_not_ignored() {
    use std::os::unix::ffi::OsStringExt as _;

    for name in [
        "DATABASE_URL",
        "ZETTEL_BIND",
        "ZETTEL_PUBLIC_URL",
        "ZETTEL_TRUSTED_PROXIES",
        "ZETTEL_OIDC_ISSUER",
        "ZETTEL_OIDC_CLIENT_SECRET",
        "ZETTEL_PASSWORD_SIGN_IN",
        "ZETTEL_NEW_WORKSPACES",
        "ZETTEL_AI",
        "ZETTEL_MCP",
        "ZETTEL_LINK_PREVIEWS",
        "ZETTEL_LINK_PREVIEWS_ALLOW",
        "ZETTEL_LINK_PREVIEWS_REFUSE",
        "ZETTEL_EMBEDS",
        "ZETTEL_PUBLIC_LINKS",
        "ZETTEL_SECRET_KEY",
        "ZETTEL_SECRET_KEY_FILE",
        "ZETTEL_SECRET_KEY_BEFORE",
        "ZETTEL_SECRET_KEY_BEFORE_FILE",
        "ZETTEL_MEANING",
        "ZETTEL_MEANING_MODEL",
        "ZETTEL_CACHE_DIR",
    ] {
        let error = Config::read(|asked| match asked {
            _ if asked == name => Some(OsString::from_vec(b"hunter2\xff".to_vec())),
            "DATABASE_URL" => Some(OsString::from(DATABASE.1)),
            _ => None,
        })
        .unwrap_err()
        .to_string();
        assert_eq!(error, format!("{name} is not valid Unicode"));
    }
}

#[test]
fn the_public_url_defaults_to_the_listen_address() {
    let config = read(&[DATABASE, ("ZETTEL_BIND", "[::1]:3000")]).unwrap();
    assert_eq!(config.public_url.origin(), "http://[::1]:3000");
    assert!(read(&[DATABASE, ("ZETTEL_BIND", "localhost")]).is_err());
    for everywhere in ["0.0.0.0:8080", "[::]:8080"] {
        let bind = ("ZETTEL_BIND", everywhere);
        let error = read(&[DATABASE, bind]).unwrap_err().to_string();
        assert!(error.contains("ZETTEL_PUBLIC_URL must be set"), "{error}");
        let url = ("ZETTEL_PUBLIC_URL", "https://notes.example.org");
        assert!(read(&[DATABASE, bind, url]).is_ok());
    }
}

#[test]
fn the_database_password_is_never_shown() {
    let shown = format!("{:?}", read(&[DATABASE]).unwrap());
    assert!(shown.contains("[redacted]"), "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");
}

#[test]
fn a_public_url_is_an_origin_as_browsers_write_it() {
    for (raw, origin, https) in [
        (
            "https://notes.example.org",
            "https://notes.example.org",
            true,
        ),
        (
            "https://notes.example.org/",
            "https://notes.example.org",
            true,
        ),
        (
            "https://Notes.Example.ORG:443",
            "https://notes.example.org",
            true,
        ),
        ("http://192.168.1.5:80/", "http://192.168.1.5", false),
        ("http://localhost:5173", "http://localhost:5173", false),
        (
            "https://bücher.example",
            "https://xn--bcher-kva.example",
            true,
        ),
    ] {
        let url = PublicUrl::parse(raw).unwrap();
        assert_eq!((url.origin(), url.is_https()), (origin, https), "{raw}");
    }
    let url = PublicUrl::parse("https://notes.example.org/").unwrap();
    assert_eq!(url.link("/reset#ab"), "https://notes.example.org/reset#ab");
}

#[test]
fn a_public_url_with_anything_else_is_refused() {
    for bad in [
        "notes.example.org",
        "ftp://notes.example.org",
        "https://",
        "https://notes.example.org/zettel",
        "https://notes.example.org?a=b",
        "https://notes.example.org/#a",
        "https://ana@notes.example.org",
        "https://ana:hunter2@notes.example.org",
    ] {
        let error = read(&[DATABASE, ("ZETTEL_PUBLIC_URL", bad)]).unwrap_err();
        assert!(!format!("{error:#}").contains("hunter2"), "{bad}");
    }
}

#[test]
fn trusted_proxies_are_ranges() {
    let list = " 10.0.0.0/8, fd00::/8,,127.0.0.1/32 ";
    let config = read(&[DATABASE, ("ZETTEL_TRUSTED_PROXIES", list)]).unwrap();
    let shown: Vec<String> = config
        .trusted_proxies
        .iter()
        .map(IpNet::to_string)
        .collect();
    assert_eq!(shown, ["10.0.0.0/8", "fd00::/8", "127.0.0.1/32"]);
    for bad in ["10.0.0.1", "10.0.0.0/33", "proxy", "10.0.0.0/8 fd00::/8"] {
        assert!(
            read(&[DATABASE, ("ZETTEL_TRUSTED_PROXIES", bad)]).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn the_keys_from_before_come_with_the_present_one_and_are_others() {
    let key = |digits: &str| digits.repeat(32);
    let (new, old, older) = (key("cd"), key("ab"), key("aa"));
    let config = |vars: &[(&'static str, &str)]| {
        let vars: Vec<_> = [DATABASE].iter().chain(vars).copied().collect();
        read(&vars)
    };
    let has_changed = |vars: &[(&'static str, &str)]| {
        let keys = config(vars).unwrap().secret_key;
        keys.is_some_and(|keys| keys.have_changed())
    };
    let present = ("ZETTEL_SECRET_KEY", new.as_str());
    let both = format!("{old} {older}\n");
    assert!(!has_changed(&[present]));
    // Empty is as good as not there.
    assert!(!has_changed(&[present, ("ZETTEL_SECRET_KEY_BEFORE", " ")]));
    assert!(has_changed(&[present, ("ZETTEL_SECRET_KEY_BEFORE", &both)]));

    let file = std::env::temp_dir().join(format!("zettel-keys-{}", std::process::id()));
    std::fs::write(&file, format!("{old}\n{older}\n")).unwrap();
    let in_file = ("ZETTEL_SECRET_KEY_BEFORE_FILE", file.to_str().unwrap());
    let from_file = has_changed(&[present, in_file]);
    let twice = config(&[present, in_file, ("ZETTEL_SECRET_KEY_BEFORE", &old)]);
    std::fs::remove_file(&file).unwrap();
    assert!(from_file);

    let words = |config: anyhow::Result<Config>| config.unwrap_err().to_string();
    assert!(words(twice).contains("not both"));
    let before = |keys: &str| words(config(&[present, ("ZETTEL_SECRET_KEY_BEFORE", keys)]));
    let same = before(&format!("{old} {new}"));
    assert!(same.contains("the same key as ZETTEL_SECRET_KEY"), "{same}");
    let half = before(&format!("{old} hunter2"));
    assert!(
        half.starts_with("ZETTEL_SECRET_KEY_BEFORE must be 64"),
        "{half}"
    );
    let alone = words(config(&[("ZETTEL_SECRET_KEY_BEFORE", &old)]));
    assert!(alone.contains("and ZETTEL_SECRET_KEY is not"), "{alone}");
    for said in [same, half, alone] {
        assert!(!said.contains(&old) && !said.contains("hunter2"), "{said}");
    }
}
