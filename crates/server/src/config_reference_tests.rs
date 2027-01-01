//! `docs/configuration.md` is the one place that lists the settings of a server. These tests compare it with the
//! code, with the chart's `values.yaml`, and with what the image and `compose.yaml` set. What the server says about a
//! wrong value is compared by the journey `settings.rs`, which starts the program.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use zettel_api::WIRE_LIMITS;
use zettel_db::SESSION_LIFETIME;
use zettel_db::files::MOST_ON_A_PAGE;
use zettel_fetch::Schemes;

use super::*;
use crate::http::connections;
use crate::log_filter::log_filter;
use crate::setting_names::{OF_COMPOSE, SETTINGS};
use crate::sso::USUAL_SCOPES;

const REFERENCE: &str = include_str!("../../../docs/configuration.md");
const README: &str = include_str!("../../../README.md");
const CHART: &str = include_str!("../../../deploy/helm/zettel/values.yaml");
const COMPOSE: &str = include_str!("../../../compose.yaml");
const DOCKERFILE: &str = include_str!("../../../Dockerfile");

/// Reads the same sources, for another list.
#[path = "text_exits_tests.rs"]
mod text_exits;
#[path = "ways_out_tests.rs"]
mod ways_out;

/// And for the list of who reads the address of a public link that is kept.
#[path = "address_exits_tests.rs"]
mod address_exits;

const DATABASE: (&str, &str) = ("DATABASE_URL", "postgres://zettel:hunter2@db/zettel");

/// Everything that has to be there with a sign-in provider.
const COMPLETE: [(&str, &str); 5] = [
    DATABASE,
    ("ZETTEL_PUBLIC_URL", "https://notes.example.org"),
    ("ZETTEL_OIDC_ISSUER", "https://auth.example.org/"),
    ("ZETTEL_OIDC_CLIENT_ID", "zettel"),
    ("ZETTEL_OIDC_CLIENT_SECRET", "hunter2"),
];

const ANOTHER_KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// Crates that are no part of the server. A new crate counts as one until it is listed here.
const NOT_IN_THE_SERVER: [&str; 10] = [
    "ai-mock",
    "cli",
    "e2e",
    "embed-mock",
    "fetch-mock",
    "find-wasm",
    "oidc-mock",
    "search-eval",
    "test-support",
    "xtask",
];

/// The first one of a name counts.
fn read(vars: &[(&str, &str)]) -> anyhow::Result<Config> {
    Config::read(|name| {
        let (_, value) = vars.iter().find(|(known, _)| *known == name)?;
        Some(OsString::from(value))
    })
}

/// The names that the settings are asked for, whether there is a provider or not.
fn asked() -> BTreeSet<String> {
    let asked = RefCell::new(BTreeSet::new());
    for vars in [&COMPLETE[..], &[DATABASE]] {
        let config = Config::read(|name| {
            asked.borrow_mut().insert(name.to_owned());
            let (_, value) = vars.iter().find(|(known, _)| *known == name)?;
            Some(OsString::from(value))
        });
        config.unwrap();
    }
    asked.into_inner()
}

/// What a file has before its tests.
fn code_in(file: &Path) -> String {
    let text = std::fs::read_to_string(file).unwrap();
    let code = text.split("\nmod tests {").next().unwrap_or_default();
    code.to_owned()
}

/// The sources of the server without their tests, by their path in `crates/`.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let crates = std::fs::read_dir(root).unwrap();
    let crates = crates.map(|entry| entry.unwrap().path());
    let mut open: Vec<PathBuf> = crates
        .filter(|path| !NOT_IN_THE_SERVER.iter().any(|name| path.ends_with(name)))
        .map(|path| path.join("src"))
        .filter(|path| path.is_dir())
        .collect();
    let mut found = Vec::new();
    while let Some(folder) = open.pop() {
        let entries = std::fs::read_dir(folder).unwrap();
        for path in entries.map(|entry| entry.unwrap().path()) {
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if path.is_dir() && !name.contains("test") {
                open.push(path);
            } else if name.ends_with(".rs") && !name.contains("test") {
                found.push((name, code_in(&path)));
            }
        }
    }
    assert!(found.len() > 300, "too few files: {}", found.len());
    found
}

/// What the server asks about, and what another part of it reads. It is no setting of Zettel, so it is in the table of those
/// alone.
const OF_OTHER_PARTS: [&str; 1] = ["RTEN_NUM_THREADS"];

#[test]
fn what_other_parts_read_is_in_their_table() {
    let table = table("Variables that other parts read");
    for name in OF_OTHER_PARTS {
        assert!(table.contains_key(name), "{name}");
    }
}

/// Every variable that the server reads. Fails if one is read past [`Config::read`] with a name that is not
/// written there.
fn all_that_is_read() -> BTreeSet<String> {
    let mut names = asked();
    let mut computed = Vec::new();
    for (file, code) in sources() {
        for after in code.split("env::var").skip(1) {
            let (_, argument) = after.split_once('(').unwrap_or_default();
            match argument.strip_prefix('"').and_then(|it| it.split_once('"')) {
                Some((name, _)) if OF_OTHER_PARTS.contains(&name) => {}
                Some((name, _)) => drop(names.insert(name.to_owned())),
                None => computed.push(file.clone()),
            }
        }
    }
    assert_eq!(
        computed,
        ["server/src/config.rs"; 3],
        "only `Config::from_env` looks for names that nobody knows, and reads any variable that it is asked for, and
         `Config::secret_key_from_env` reads those of the secret keys as it does"
    );
    names
}

/// The section of each variable, by its name.
fn sections() -> BTreeMap<String, &'static str> {
    let sections = REFERENCE.split("\n#").filter_map(|section| {
        let (title, text) = section.split_once('\n')?;
        let name = title.strip_prefix("## `")?.strip_suffix('`')?;
        let is_variable = !name.contains(|c: char| c.is_ascii_lowercase());
        is_variable.then(|| (name.to_owned(), text))
    });
    sections.collect()
}

/// The first line of a section that begins with `- **<what>:** `, without that.
fn line(section: &'static str, what: &str) -> Option<&'static str> {
    let start = format!("- **{what}:** ");
    section.lines().find_map(|line| line.strip_prefix(&start))
}

/// What is between backticks at the beginning, or else the first word.
fn value(text: &str) -> &str {
    let text = text.trim();
    match text.strip_prefix('`') {
        Some(code) => code.split('`').next().unwrap_or_default(),
        None => text
            .split([' ', ',', '.', ':', ';'])
            .next()
            .unwrap_or_default(),
    }
}

/// The first two columns of the table under a heading, if the first is a name in backticks.
fn table(heading: &str) -> BTreeMap<String, String> {
    let (_, text) = REFERENCE.split_once(&format!(" {heading}\n")).unwrap();
    let text = text.split("\n#").next().unwrap();
    let rows = text.lines().filter(|line| line.starts_with("| `"));
    rows.map(|row| {
        let mut cells = row.split('|').skip(1).map(value);
        (
            cells.next().unwrap().to_owned(),
            cells.next().unwrap().to_owned(),
        )
    })
    .collect()
}

/// The names in `text` that look like settings of Zettel.
fn mentioned(text: &str) -> BTreeSet<String> {
    let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let ours = words.filter(|word| word.starts_with("ZETTEL_"));
    ours.map(str::to_owned).collect()
}

/// What `compose.yaml` takes from the file `.env` for itself, with the default.
fn of_compose() -> BTreeMap<String, String> {
    let places = COMPOSE.split("${").skip(1);
    let places = places.map(|text| text.split_once('}').unwrap().0);
    places
        .map(|place| match place.split_once(":-") {
            Some((name, default)) => (name.to_owned(), default.to_owned()),
            None => {
                let (name, _) = place.split_once(":?").unwrap();
                (name.to_owned(), "required".to_owned())
            }
        })
        .collect()
}

/// `required` if there is no server without it, although everything else is there.
fn needed(name: &str) -> String {
    let mut vars = COMPLETE.to_vec();
    vars.insert(0, (name, ""));
    let refused = read(&vars).is_err_and(|error| error.to_string().contains(name));
    if refused { "required" } else { "none" }.to_owned()
}

/// The default of each variable, as the server has it.
fn defaults() -> BTreeMap<String, String> {
    let bare = read(&[DATABASE]).unwrap();
    let sso = read(&COMPLETE).unwrap().sso.unwrap();
    let keyed = read(&[DATABASE, ("ZETTEL_SECRET_KEY", ANOTHER_KEY)]).unwrap();
    let keyed = keyed.secret_key;
    let none = |is_none: bool| if is_none { "none" } else { "something" }.to_owned();
    let cache = bare.cache_dir.strip_prefix(std::env::temp_dir()).unwrap();
    let filter = |raw: Option<&str>| log_filter(raw.map(OsString::from)).unwrap().to_string();
    assert_eq!(filter(None), filter(Some("info")));
    assert_eq!(bare.memory, Memory::of_this_process());
    let LinkPreviews::On(fetched) = &bare.link_previews else {
        panic!("previews are off");
    };
    let defaults = [
        ("DATABASE_URL", needed("DATABASE_URL")),
        ("RUST_LOG", "info".to_owned()),
        ("ZETTEL_BIND", bare.bind.to_string()),
        (
            "ZETTEL_AI",
            match bare.ai {
                Ai::On => "on",
                Ai::Off => "off",
            }
            .to_owned(),
        ),
        (
            "ZETTEL_CACHE_DIR",
            Path::new("/tmp").join(cache).display().to_string(),
        ),
        (
            "ZETTEL_EMBEDS",
            match bare.embeds {
                Embeds::On => "on",
                Embeds::Off => "off",
            }
            .to_owned(),
        ),
        (
            "ZETTEL_LINK_PREVIEWS",
            match &bare.link_previews {
                LinkPreviews::On(rules) if rules.schemes() == Schemes::OnlyHttps => "on",
                LinkPreviews::On(_) => "with-http",
                LinkPreviews::Off => "off",
            }
            .to_owned(),
        ),
        (
            "ZETTEL_LINK_PREVIEWS_ALLOW",
            none(fetched.allowed().is_empty()),
        ),
        (
            "ZETTEL_LINK_PREVIEWS_REFUSE",
            none(fetched.refused().is_empty()),
        ),
        (
            "ZETTEL_MCP",
            match bare.mcp {
                Mcp::On => "on",
                Mcp::Off => "off",
            }
            .to_owned(),
        ),
        (
            "ZETTEL_MEANING",
            match bare.meaning {
                ByMeaning::On | ByMeaning::WherePossible => "on",
                ByMeaning::Off => "off",
            }
            .to_owned(),
        ),
        ("ZETTEL_MEANING_MODEL", none(bare.meaning_model.is_none())),
        ("ZETTEL_MEMORY", "found".to_owned()),
        (
            "ZETTEL_NEW_WORKSPACES",
            match bare.new_workspaces {
                WorkspaceMakers::Anyone => "anyone",
                WorkspaceMakers::Admins => "admins",
            }
            .to_owned(),
        ),
        ("ZETTEL_OIDC_ADMIN_GROUP", none(sso.admin_group.is_none())),
        (
            "ZETTEL_OIDC_AUTO_REDIRECT",
            (sso.auto_redirect == crate::sso::AutoRedirect::On).to_string(),
        ),
        ("ZETTEL_OIDC_CLIENT_ID", needed("ZETTEL_OIDC_CLIENT_ID")),
        (
            "ZETTEL_OIDC_CLIENT_SECRET",
            needed("ZETTEL_OIDC_CLIENT_SECRET"),
        ),
        (
            "ZETTEL_OIDC_CLIENT_SECRET_FILE",
            needed("ZETTEL_OIDC_CLIENT_SECRET_FILE"),
        ),
        ("ZETTEL_OIDC_GROUPS", none(sso.groups.is_empty())),
        ("ZETTEL_OIDC_ISSUER", none(bare.sso.is_none())),
        ("ZETTEL_OIDC_NAME", sso.name.as_str().to_owned()),
        (
            "ZETTEL_OIDC_NEW_ACCOUNTS",
            sso.new_accounts.as_str().to_owned(),
        ),
        ("ZETTEL_OIDC_SCOPES", USUAL_SCOPES.to_owned()),
        ("ZETTEL_OIDC_SESSION_DAYS", sso.session_days.to_string()),
        ("ZETTEL_OIDC_WORKSPACES", none(sso.workspaces.is_empty())),
        (
            "ZETTEL_PASSWORD_SIGN_IN",
            bare.password_sign_in.as_str().to_owned(),
        ),
        (
            "ZETTEL_PUBLIC_LINKS",
            match bare.public_links {
                PublicLinks::On => "on",
                PublicLinks::Off => "off",
            }
            .to_owned(),
        ),
        ("ZETTEL_PUBLIC_URL", bare.public_url.origin().to_owned()),
        ("ZETTEL_SECRET_KEY", none(bare.secret_key.is_none())),
        (
            "ZETTEL_SECRET_KEY_BEFORE",
            none(!keyed.is_some_and(|keys| keys.have_changed())),
        ),
        (
            "ZETTEL_SECRET_KEY_BEFORE_FILE",
            needed("ZETTEL_SECRET_KEY_BEFORE_FILE"),
        ),
        ("ZETTEL_SECRET_KEY_FILE", needed("ZETTEL_SECRET_KEY_FILE")),
        (
            "ZETTEL_TRUSTED_PROXIES",
            none(bare.trusted_proxies.is_empty()),
        ),
    ];
    defaults
        .map(|(name, default)| (name.to_owned(), default))
        .into()
}

#[test]
fn the_reference_has_every_variable_that_is_read_and_no_other() {
    let sections: BTreeSet<String> = sections().into_keys().collect();
    assert_eq!(
        sections,
        all_that_is_read(),
        "the sections of docs/configuration.md, and what the server reads"
    );
}

#[test]
fn a_name_that_is_no_setting_is_found_among_all_that_are() {
    let mut read = asked();
    read.retain(|name| name.starts_with("ZETTEL_"));
    assert_eq!(BTreeSet::from(SETTINGS.map(str::to_owned)), read);
    let mut compose: BTreeSet<String> = of_compose().into_keys().collect();
    compose.retain(|name| name.starts_with("ZETTEL_") && !read.contains(name));
    assert_eq!(BTreeSet::from(OF_COMPOSE.map(str::to_owned)), compose);
}

#[test]
fn the_defaults_in_the_reference_are_those_of_the_code() {
    let documented = sections().into_iter().map(|(name, section)| {
        let default = line(section, "Default").map(value);
        let default = default.unwrap_or_else(|| panic!("{name} says nothing of its default"));
        (name, default.to_owned())
    });
    assert_eq!(
        documented.collect::<BTreeMap<_, _>>(),
        defaults(),
        "docs/configuration.md, and the code"
    );
}

#[test]
fn every_section_says_the_same_things_and_its_example_works() {
    for (name, section) in sections() {
        for what in ["Values", "Depends on"] {
            assert!(line(section, what).is_some(), "{name} has no {what:?}");
        }
        let example = line(section, "Example").map(value);
        let example = example.unwrap_or_else(|| panic!("{name} has no example"));
        let (named, example) = example.split_once('=').unwrap();
        assert_eq!(named, name);
        // A file that is not there, and the log is not among the settings of `Config`.
        if name.ends_with("_FILE") {
            continue;
        } else if name == "RUST_LOG" {
            log_filter(Some(example.into())).unwrap();
        } else {
            let mut vars = COMPLETE.to_vec();
            vars.insert(0, (&name, example));
            if name == "ZETTEL_SECRET_KEY_BEFORE" {
                // It says nothing without the one that has taken its place.
                vars.push(("ZETTEL_SECRET_KEY", ANOTHER_KEY));
            }
            read(&vars).unwrap_or_else(|error| panic!("{name}={example}: {error:#}"));
        }
    }
}

#[test]
fn the_values_of_the_chart_name_every_variable() {
    let lines = CHART
        .lines()
        .map(|line| line.trim_start_matches([' ', '#']));
    let named: BTreeSet<&str> = lines
        .filter_map(|line| Some(line.split_once(':')?.0))
        .collect();
    let read = all_that_is_read();
    let missing: Vec<&String> = read
        .iter()
        .filter(|name| !named.contains(name.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "not in deploy/helm/zettel/values.yaml: {missing:?}"
    );
}

#[test]
fn nothing_names_a_variable_that_nobody_reads() {
    let mut known = all_that_is_read();
    known.extend(of_compose().into_keys());
    // The beginnings of several, and one that Kubernetes would make by itself.
    known.extend(["ZETTEL_", "ZETTEL_OIDC_", "ZETTEL_PORT"].map(str::to_owned));
    // What the reference shows as misspelled.
    known.insert("ZETTEL_PUBLC_URL".to_owned());
    for (file, text) in [
        ("docs/configuration.md", REFERENCE),
        ("README.md", README),
        ("values.yaml", CHART),
        ("compose.yaml", COMPOSE),
    ] {
        let unknown: Vec<String> = mentioned(text).difference(&known).cloned().collect();
        assert!(unknown.is_empty(), "{file}: {unknown:?}");
    }
}

#[test]
fn what_the_image_and_compose_set_is_in_the_reference() {
    let image = DOCKERFILE
        .lines()
        .filter_map(|line| line.strip_prefix("ENV ")?.split_once('='));
    let image: BTreeMap<String, String> = image
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    assert_eq!(table("What the container image sets by itself"), image);
    // The file `.env` goes to the server as a whole, so what must not change is said again.
    for (name, value) in image.iter().filter(|(name, _)| name.starts_with("ZETTEL_")) {
        let line = format!("\n      {name}: {value}\n");
        assert!(COMPOSE.contains(&line), "compose.yaml does not set {name}");
    }

    let read = all_that_is_read();
    let mut compose = of_compose();
    compose.retain(|name, _| !read.contains(name));
    assert_eq!(table("With Docker Compose"), compose);
}

#[test]
fn what_nobody_can_change_is_as_it_is_written_down() {
    let (_, text) = REFERENCE.split_once(" What nobody can change\n").unwrap();
    let text = text.split("\n#").next().unwrap();
    let days = SESSION_LIFETIME.as_secs() / (24 * 60 * 60);
    for (what, number) in [
        ("Blocks on one page", WIRE_LIMITS.page_blocks.to_string()),
        ("Files on one page", MOST_ON_A_PAGE.to_string()),
        (
            "Public links of one page",
            WIRE_LIMITS.public_links_per_page.to_string(),
        ),
        ("Connections at once", connections::TOTAL.to_string()),
        ("Days until", days.to_string()),
    ] {
        let row = text.lines().find(|line| line.contains(what)).unwrap();
        let written = row.rsplit('|').nth(1).unwrap().trim().replace(',', "");
        assert_eq!(written, number, "{what}");
    }
}

/// A bar inside of code ends a cell all the same, and what comes after it is in another column or gone.
#[test]
fn every_row_of_a_table_has_as_many_cells_as_its_head() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let cells = |line: &str| line.replace("\\|", "").matches('|').count();
    for path in std::fs::read_dir(docs)
        .unwrap()
        .map(|it| it.unwrap().path())
    {
        if path.extension().is_none_or(|it| it != "md") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut head = None;
        for line in text.lines() {
            if !line.starts_with('|') {
                head = None;
                continue;
            }
            let expected = *head.get_or_insert_with(|| cells(line));
            assert_eq!(cells(line), expected, "{}: {line}", path.display());
        }
    }
}
