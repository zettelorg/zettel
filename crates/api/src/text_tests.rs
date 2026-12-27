use std::fmt::Debug;

use ts_rs::Config;
use utoipa::PartialSchema as _;

use super::*;
use crate::SearchText;

/// `accepted` as it is stored, or the message.
fn read<T>(raw: &str) -> Result<String, String>
where
    T: TryFrom<String> + Into<String>,
    T::Error: ToString,
{
    T::try_from(raw.to_owned())
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Checks the length limits of `T` with copies of `unit`, and that `T` refuses each of `bad`.
fn assert_limits<T>(unit: &str, min: usize, max: usize, bad: &[&str])
where
    T: TryFrom<String> + Into<String> + Debug,
    T::Error: ToString,
{
    for length in [min, max] {
        let text = unit.repeat(length);
        assert_eq!(read::<T>(&text).as_ref(), Ok(&text), "{length}");
    }
    let past_max = unit.repeat(max + 1);
    assert!(read::<T>(&past_max).is_err(), "one past the maximum");
    if let Some(below) = min.checked_sub(1) {
        assert!(read::<T>(&unit.repeat(below)).is_err(), "one below");
    }
    for text in bad {
        let refused = read::<T>(text).unwrap_err();
        assert!(!refused.contains("SECRET"), "{refused}");
    }
}

#[test]
fn names_keep_their_limits() {
    let bad = [" ", "a\0b", "a\nb"];
    assert_limits::<DisplayName>("é", 1, 100, &bad);
    assert_limits::<WorkspaceName>("é", 1, 100, &bad);
    assert_limits::<GroupName>("é", 1, 100, &bad);
    assert_limits::<TokenName>("é", 1, 100, &bad);
    assert_limits::<SpaceName>("é", 1, 100, &bad);
    assert_limits::<TakeoverReason>("é", 1, 500, &bad);
    assert_limits::<ProviderName>("é", 1, 40, &bad);
}

#[test]
fn titles_and_labels_may_be_empty_and_are_trimmed() {
    let bad = ["a\0b", "a\nb", "a\u{202e}b"];
    assert_limits::<PageTitle>("é", 0, 500, &bad);
    assert_limits::<InviteLabel>("é", 0, 100, &bad);
    assert_eq!(read::<PageTitle>("  a b \n").as_deref(), Ok("a b"));
    assert_eq!(read::<InviteLabel>("  ").as_deref(), Ok(""));
    let composed = read::<PageTitle>(" Cafe\u{301} ");
    assert_eq!(composed.as_deref(), Ok("Caf\u{e9}"));
}

#[test]
fn an_email_address_is_lower_case_ascii_with_one_at() {
    assert_eq!(
        read::<EmailAddress>("Ana.B+x@Example.ORG").as_deref(),
        Ok("ana.b+x@example.org")
    );
    assert!(read::<EmailAddress>("a@b").is_ok());
    let longest = format!("{}@example.org", "a".repeat(254 - 12));
    assert!(read::<EmailAddress>(&longest).is_ok());
    assert!(read::<EmailAddress>(&format!("a{longest}")).is_err());
    for bad in [
        "",
        "@",
        "a@",
        "@b",
        "ab",
        "abc",
        "a@@b",
        "a@b@c",
        "a b@c",
        " a@b",
        "a@b ",
        "a@b\n",
        "a\0@b",
        "é@b.org",
        "a@bücher.de",
    ] {
        assert!(read::<EmailAddress>(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_slug_has_letters_digits_and_inner_hyphens() {
    assert_limits::<WorkspaceSlug>(
        "a",
        1,
        48,
        &["-a", "a-", "-", "A", "a_b", "a b", "é", "a\0"],
    );
    assert_eq!(read::<WorkspaceSlug>("a--9").as_deref(), Ok("a--9"));
}

#[test]
fn a_slug_made_from_a_name_is_always_valid() {
    let at_the_cut = format!("{} b", "a".repeat(47));
    for (name, want) in [
        ("Smith Family!", "smith-family"),
        ("  Q&A -- 2026 ", "q-a-2026"),
        ("Ana's workspace", "ana-workspace"),
        ("The Smiths’s Café, Ben's", "the-smiths-caf-ben"),
        (
            "Rock'n'Roll, O'Sullivan's son",
            "rock-n-roll-o-sullivan-son",
        ),
        ("Аня's workspace", "workspace"),
        ("日本", "workspace"),
        ("", "workspace"),
        (at_the_cut.as_str(), &"a".repeat(47)),
        (&"x".repeat(200), &"x".repeat(48)),
    ] {
        let slug = WorkspaceSlug::from_name(name);
        assert_eq!(slug.as_str(), want, "{name}");
        assert!(read::<WorkspaceSlug>(slug.as_str()).is_ok(), "{name}");
    }
}

#[test]
fn a_provider_key_is_a_short_word_for_an_address() {
    let bad = [
        "Oidc", "1oidc", "-oidc", "o_idc", "o idc", "o/idc", "é", "o\n",
    ];
    assert_limits::<ProviderKey>("a", 1, 32, &bad);
    assert_eq!(read::<ProviderKey>("a-1-").as_deref(), Ok("a-1-"));
}

/// Whoever wrote the address of a sign-in chose where it leads afterwards. `Location` is made from
/// this, so it must stay on this server whatever a browser makes of it.
#[test]
fn a_return_path_stays_inside_the_app() {
    let longest = format!("/w/{}", "a".repeat(ReturnPath::MAX_CHARS - 3));
    assert_eq!(longest.len(), 500);
    for good in [
        "/",
        "/w/family",
        "/w/family/p/a.b..c-0190b2f07c3a7e4b9a510242ac120002?q=a%20b#h",
        "/account/security",
        "/admin/sso",
        &longest,
    ] {
        assert_eq!(read::<ReturnPath>(good).as_deref(), Ok(good));
    }
    for bad in [
        "",
        "w/family",
        "/w",
        "/login",
        "/api/x",
        "/web/x",
        "/W/family",
        "/?next=/w/family",
        "https://evil.test",
        "https://evil.test/w/",
        "//evil.test",
        "//evil.test/w/",
        "/\\evil.test",
        "/w/\\evil.test",
        "/w//evil.test",
        "/w/../api",
        "/w/x/..",
        "/w/x/..?a",
        "/w/x/..#a",
        "/w/./x",
        "/w/%2e%2e/x",
        "/w/%2E./x",
        "/w/.%2e",
        "/w/%2e",
        "/w/a\tb",
        "\t/w/a",
        "/w/a\r\nSet-Cookie: a=b",
        "/w/a b",
        "/w/a\0",
        "/w/é",
        &format!("{longest}a"),
    ] {
        assert!(read::<ReturnPath>(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn an_icon_is_an_emoji() {
    let bad = ["a", "7", "!", "📄 ", "\u{200d}", "\u{fe0f}", "📄\0", "📄\n"];
    assert_limits::<Icon>("📄", 1, 16, &bad);
    for good in ["❤\u{fe0f}", "👩\u{200d}💻", "🇳🇱", "1\u{fe0f}\u{20e3}"] {
        assert!(read::<Icon>(good).is_ok(), "{good}");
    }
}

#[test]
fn positions_sort_by_byte() {
    assert_limits::<Position>("a", 2, 200, &["a ", "a-", "aé", "a\0"]);
    let position = |raw: &str| Position::try_from(raw.to_owned()).unwrap();
    assert!(position("Zz") < position("a0"));
    assert!(position("a0") < position("a0V"));
    assert!(position("a0V") < position("aA"));
}

#[test]
fn a_new_password_is_taken_as_typed() {
    assert_limits::<NewPassword>("é", 10, 200, &["SECRET"]);
    assert_eq!(
        read::<NewPassword>("  ten chars").as_deref(),
        Ok("  ten chars")
    );
    assert_limits::<PasswordInput>("é", 0, 1000, &[]);
}

#[test]
fn passwords_are_not_shown_by_debug() {
    let text = "correct horse battery".to_owned();
    let new = NewPassword::try_from(text.clone()).unwrap();
    let typed = PasswordInput::try_from(text.clone()).unwrap();
    assert_eq!(
        format!("{new:?} {typed:?}"),
        "NewPassword(..) PasswordInput(..)"
    );
    assert_eq!((new.expose(), typed.expose()), (&*text, &*text));
}

#[test]
fn text_the_server_makes_is_branded_and_text_people_type_is_not() {
    let config = Config::new();
    assert_eq!(
        WorkspaceSlug::decl(&config),
        r#"type WorkspaceSlug = { "__brand": "WorkspaceSlug" } & string;"#
    );
    assert_eq!(
        Position::decl(&config),
        r#"type Position = { "__brand": "Position" } & string;"#
    );
    assert_eq!(EmailAddress::decl(&config), "type EmailAddress = string;");
}

#[test]
fn a_message_names_the_limits_that_are_checked() {
    assert_eq!(
        read::<WorkspaceSlug>("").unwrap_err(),
        "workspace address must be 1 to 48 lower-case letters, digits and hyphens, with no hyphen \
         at either end"
    );
    assert_eq!(
        read::<PasswordInput>(&"x".repeat(1001)).unwrap_err(),
        "password must be 0 to 1000 characters long"
    );
}

/// Every character between two letters, so that the document cannot go stale. Not alone: the
/// server trims a title first, and so takes a line break by itself as no title.
#[test]
fn the_pattern_of_a_single_line_accepts_what_the_server_accepts() {
    let pattern = regex::Regex::new(SINGLE_LINE_PATTERN).unwrap();
    for c in char::MIN..=char::MAX {
        let inside = format!("a{c}b");
        assert_eq!(
            pattern.is_match(&inside),
            read::<PageTitle>(&inside).is_ok(),
            "{c:?}"
        );
        assert_eq!(
            pattern.is_match(&inside),
            read::<InviteLabel>(&inside).is_ok(),
            "{c:?}"
        );
    }
    assert!(pattern.is_match(""));
}

#[test]
fn a_single_line_is_documented_under_the_format_that_its_pattern_is_for() {
    for schema in [
        PageTitle::schema(),
        InviteLabel::schema(),
        SearchText::schema(),
    ] {
        let schema = serde_json::to_value(schema).unwrap();
        assert_eq!(schema["format"], SINGLE_LINE, "{schema}");
    }
}

#[test]
fn any_text_gives_a_title() {
    for (raw, expected) in [
        ("Plan", "Plan".to_owned()),
        ("", String::new()),
        ("\n", String::new()),
        ("a\u{0}b\r\nc", "a b  c".to_owned()),
        ("\u{202e}gpj.exe", "gpj.exe".to_owned()),
        (&"é".repeat(501), "é".repeat(500)),
        // Decomposed, so each is two characters before it is composed.
        (&"e\u{301}".repeat(500), "é".repeat(500)),
        (&format!("{} b", "a".repeat(499)), "a".repeat(499)),
    ] {
        let title = PageTitle::nearest(raw);
        assert_eq!(title.as_str(), expected, "{raw:?}");
        assert_eq!(PageTitle::try_from(title.as_str().to_owned()), Ok(title));
    }
}

#[test]
fn a_title_with_a_suffix_is_cut_in_front_of_it() {
    let long = "a".repeat(PageTitle::MAX_CHARS);
    for (raw, expected) in [
        ("Notes", "Notes (2)".to_owned()),
        (&*long, format!("{} (2)", &long[4..])),
        // The cut is behind a space, and no two of them end up in front of the suffix.
        (
            &*format!("{} bcdef", "a".repeat(PageTitle::MAX_CHARS - 5)),
            format!("{} (2)", "a".repeat(PageTitle::MAX_CHARS - 5)),
        ),
    ] {
        let title = PageTitle::nearest(raw).with_suffix(" (2)");
        assert_eq!(title.as_str(), expected, "{raw:?}");
    }
}
