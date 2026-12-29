use super::super::pin_parsers::*;
use super::*;

fn good() -> Pins {
    Pins {
        mise_rust: "1.98.1".into(),
        locked_rust: vec!["1.98.1".into()],
        toolchain_channel: "1.98.1".into(),
        cargo_rust_version: "1.98.1".into(),
        docker_rust: vec!["1.98.1".into()],
        mise_node: "24.19.0".into(),
        docker_node: vec!["24.19.0".into(), "24.19.0".into()],
        engines_node: ">=24.19.0".into(),
        mise_pnpm: "11.22.0".into(),
        package_manager: "pnpm@11.22.0+sha512.abc".into(),
        dev_engines: DevEngine {
            name: "pnpm".into(),
            version: "11.22.0".into(),
            on_fail: Some("error".into()),
        },
        docker_pnpm: vec!["11.22.0".into()],
        npm_playwright: "1.60.0".into(),
        docker_playwright: vec!["1.60.0".into()],
        test_postgres: "18-alpine".into(),
        mise_postgres: vec!["18-alpine".into()],
        compose_postgres: vec!["18-alpine".into()],
        aborting_profiles: Vec::new(),
        renovate_ages: vec!["3 days".into(), "3 days".into()],
        pnpm_min_age: "4320".into(),
        desktop_node: vec!["24.19.0".into()],
        desktop_playwright: vec!["1.60.0".into()],
        desktop_min_age: "4320".into(),
        desktop_by_name_alone: Vec::new(),
    }
}

#[test]
fn mise_tool_accepts_string_and_table_forms() {
    let text = r#"
[tools]
rust = { version = "1.98.1", components = "rustfmt,clippy" }
node = "24.19.0"
"npm:pnpm" = "11.22.0"
"#;
    assert_eq!(mise_tool(text, &["rust"]).ok().as_deref(), Some("1.98.1"));
    assert_eq!(mise_tool(text, &["node"]).ok().as_deref(), Some("24.19.0"));
    assert_eq!(
        mise_tool(text, &["pnpm", "npm:pnpm"]).ok().as_deref(),
        Some("11.22.0")
    );
}

#[test]
fn mise_tool_errors() {
    let cases: &[(&str, &str)] = &[
        ("[env]\nX = \"1\"\n", "no [tools] table"),
        ("[tools]\nnode = \"24\"\n", "does not pin any of: rust"),
        (
            "[tools]\nrust = [\"1\", \"2\"]\n",
            "must be a version string",
        ),
        (
            "[tools]\nrust = { components = \"x\" }\n",
            "must be a version string",
        ),
        ("not = = toml", "cannot parse"),
    ];
    for (text, want) in cases {
        let err = mise_tool(text, &["rust"]).err().map(|e| format!("{e:#}"));
        assert!(
            err.as_deref().is_some_and(|e| e.contains(want)),
            "{text}: {err:?}"
        );
    }
}

#[test]
fn toolchain_channel_cases() {
    let text = "[toolchain]\nchannel = \"1.98.1\"\ncomponents = [\"clippy\"]\n";
    assert_eq!(toolchain_channel(text).ok().as_deref(), Some("1.98.1"));
    assert!(toolchain_channel("[toolchain]\n").is_err());
}

#[test]
fn locked_rust_cases() {
    let text = "[[tools.node]]\nversion = \"24.19.0\"\n[[tools.rust]]\nversion = \"1.98.1\"\n\
                [tools.rust.options]\ncomponents = \"clippy\"\n[[tools.rust]]\nversion = \"1.97.0\"\n";
    assert_eq!(locked_rust(text).unwrap(), vec!["1.98.1", "1.97.0"]);
    assert!(locked_rust("[[tools.node]]\nversion = \"24.19.0\"\n").is_err());
    assert!(locked_rust("[[tools.rust]]\nbackend = \"core:rust\"\n").is_err());
}

#[test]
fn cargo_rust_version_cases() {
    let text = "[workspace.package]\nedition = \"2024\"\nrust-version = \"1.98.1\"\n";
    assert_eq!(cargo_rust_version(text).unwrap(), "1.98.1");
    assert!(cargo_rust_version("[workspace.package]\nedition = \"2024\"\n").is_err());
    assert!(cargo_rust_version("[package]\nrust-version = \"1.98.1\"\n").is_err());
}

#[test]
fn docker_args_cases() {
    let text = "ARG RUST_VERSION=1.98.1\nFROM rust:${RUST_VERSION}\n  arg NODE_VERSION=\"24.19.0\"\n\
                ARG RUST_VERSION_EXTRA=9\nARG NODE_VERSION\n# ARG RUST_VERSION=0.0.0\n";
    assert_eq!(docker_args(text, "RUST_VERSION"), vec!["1.98.1"]);
    assert_eq!(docker_args(text, "NODE_VERSION"), vec!["24.19.0"]);
    assert!(docker_args(text, "MISSING").is_empty());
}

#[test]
fn playwright_images_cases() {
    let text = "# FROM mcr.microsoft.com/playwright:v0.0.0-noble\n\
                FROM mcr.microsoft.com/playwright:v1.60.0-noble AS browsers\nFROM node:24\n\
                from --platform=linux/amd64 mcr.microsoft.com/playwright:v1.61.0\n\
                FROM mcr.microsoft.com/playwright/python:v1.59.0\n\
                FROM mcr.microsoft.com/playwright:v1.62.0-noble@sha256:abc\n\
                FROM mcr.microsoft.com/playwright:latest\n";
    assert_eq!(
        playwright_images(text),
        vec!["1.60.0", "1.61.0", "1.62.0", "latest"]
    );
    assert!(playwright_images("FROM node:24\n").is_empty());
}

#[test]
fn images_by_name_alone_cases() {
    let digest = "a".repeat(64);
    let text = format!(
        "# FROM node:1\nFROM node:24-slim@sha256:{digest} AS node\nFROM node AS second\n\
         from --platform=linux/amd64 ghcr.io/example/tool:1.2.3 as tool\nFROM scratch AS empty\n\
         FROM tool\nFROM node:24@sha256:abc\nFROM node:24@sha256:{}\n\
         FROM example.org:5000/a/b@sha256:{digest}\nFROM node:${{NODE_VERSION}}-slim\n",
        "A".repeat(64)
    );
    assert_eq!(
        images_by_name_alone(&text),
        vec![
            "ghcr.io/example/tool:1.2.3".to_owned(),
            "node:24@sha256:abc".to_owned(),
            format!("node:24@sha256:{}", "A".repeat(64)),
            "node:${NODE_VERSION}-slim".to_owned(),
        ]
    );
    assert!(images_by_name_alone("RUN echo FROM node:24\n").is_empty());
}

#[test]
fn yaml_top_scalar_cases() {
    let text = "packages:\n  - .\n  minimumReleaseAge: 1\nminimumReleaseAge: 4320 # 3 days\n";
    assert_eq!(
        yaml_top_scalar(text, "minimumReleaseAge").as_deref(),
        Some("4320")
    );
    assert_eq!(
        yaml_top_scalar("minimumReleaseAge: '60'\n", "minimumReleaseAge").as_deref(),
        Some("60")
    );
    assert_eq!(yaml_top_scalar("other: 1\n", "minimumReleaseAge"), None);
}

#[test]
fn renovate_ages_cases() {
    let text = r#"{
  minimumReleaseAge: "3 days",
  packageRules: [
    { "minimumReleaseAge": "3 days" },
    // minimumReleaseAge: "0 days",
    { minimumReleaseAge: '1 day', },
  ],
}"#;
    assert_eq!(renovate_ages(text), vec!["3 days", "3 days", "1 day"]);
    assert_eq!(renovate_ages("{ minimumReleaseAge: 3, }"), vec!["3"]);
}

#[test]
fn package_json_cases() {
    let dev =
        r#""devEngines":{"packageManager":{"name":"pnpm","version":"11.22.0","onFail":"error"}}"#;
    let tests = r#""devDependencies":{"@playwright/test":"1.60.0"}"#;
    let text = format!(
        r#"{{"packageManager":"pnpm@11.22.0","engines":{{"node":">=24.19.0"}},{dev},{tests}}}"#
    );
    let parsed = package_json(&text).ok();
    assert_eq!(
        parsed,
        Some(PackageJson {
            package_manager: "pnpm@11.22.0".to_owned(),
            engines_node: ">=24.19.0".to_owned(),
            dev_engines: DevEngine {
                name: "pnpm".to_owned(),
                version: "11.22.0".to_owned(),
                on_fail: Some("error".to_owned()),
            },
            playwright: "1.60.0".to_owned(),
        })
    );
    let no_on_fail = r#"{"packageManager":"pnpm@1","engines":{"node":">=1"},
        "devEngines":{"packageManager":{"name":"pnpm","version":"1"}},
        "devDependencies":{"@playwright/test":"1"}}"#;
    assert_eq!(
        package_json(no_on_fail).ok().map(|p| p.dev_engines.on_fail),
        Some(None)
    );
    let errors: &[(String, &str)] = &[
        (
            format!(r#"{{"engines":{{"node":">=1"}},{dev}}}"#),
            "packageManager",
        ),
        (format!(r#"{{"packageManager":"pnpm@1",{dev}}}"#), "engines"),
        (
            r#"{"packageManager":"pnpm@1","engines":{"node":">=1"}}"#.to_owned(),
            "devEngines",
        ),
        (
            r#"{"packageManager":"pnpm@1","engines":{"node":">=1"},
               "devEngines":{"packageManager":[{"name":"pnpm","version":"1"}]}}"#
                .to_owned(),
            "devEngines",
        ),
        (
            r#"{"packageManager":"pnpm@1","engines":{"node":">=1"},
               "devEngines":{"packageManager":{"name":"pnpm"}}}"#
                .to_owned(),
            "\"version\"",
        ),
        (
            format!(r#"{{"packageManager":"pnpm@1","engines":{{"node":">=1"}},{dev}}}"#),
            "@playwright/test",
        ),
    ];
    for (text, want) in errors {
        let err = package_json(text).err().map(|e| format!("{e:#}"));
        assert!(
            err.as_deref().is_some_and(|e| e.contains(want)),
            "{text}: {err:?}"
        );
    }
}

#[test]
fn postgres_tags_are_read_from_code_and_from_tasks() {
    let code =
        "/// Not `POSTGRES_TAG: &str = \"1\"`.\npub const POSTGRES_TAG: &str = \"18-alpine\";\n";
    assert_eq!(postgres_tag(code).ok().as_deref(), Some("18-alpine"));
    assert!(postgres_tag("pub const OTHER: &str = \"18\";").is_err());

    let tasks = "# docker run postgres:1\n\
                 run = \"docker run -e A=postgres://a:b@c/postgres postgres:18-alpine\"\n\
                 run = 'docker run postgres:17'\n";
    assert_eq!(postgres_images(tasks), ["18-alpine", "17"]);

    let compose =
        "    # postgres:1\n      URL: postgres://zettel@db/zettel\n    image: postgres:18-alpine\n";
    assert_eq!(postgres_images(compose), ["18-alpine"]);
}

#[test]
fn a_profile_that_aborts_is_found_wherever_it_says_so() {
    let text = "[profile.release]\nlto = \"thin\"\npanic = \"abort\"\n\
                [profile.browser]\npanic = \"unwind\"\n[profile.dev.package.a]\nopt-level = 2\n\
                [profile.small]\ninherits = \"release\"\npanic = \"abort\"\n";
    assert_eq!(aborting_profiles(text).unwrap(), ["release", "small"]);
    assert!(
        aborting_profiles("# panic = \"abort\"\n[alias]\n")
            .unwrap()
            .is_empty()
    );
    assert!(aborting_profiles("not = = toml").is_err());
}

#[test]
fn small_helpers() {
    assert_eq!(
        pnpm_from_package_manager("pnpm@11.22.0+sha512.x"),
        Some("11.22.0")
    );
    assert_eq!(pnpm_from_package_manager("yarn@4.0.0"), None);
    assert_eq!(parse_version("v24.19.0"), Some(vec![24, 19, 0]));
    assert_eq!(parse_version("24.x"), None);
    assert_eq!(lower_bound(">= 24.19.0"), Some(vec![24, 19, 0]));
    assert_eq!(lower_bound("^24.19.0"), None);
    let durations: &[(&str, Option<u64>)] = &[
        ("3 days", Some(4320)),
        ("1 day", Some(1440)),
        ("12 hours", Some(720)),
        ("30 minutes", Some(30)),
        ("3d", None),
        ("three days", None),
        ("3 weeks", None),
    ];
    for (value, want) in durations {
        assert_eq!(duration_minutes(value), *want, "{value}");
    }
}

#[test]
fn consistent_pins_pass() {
    let report = evaluate(&good());
    assert!(report.ok(), "{}", report.render_failure());
}

/// Each mutation must fail exactly the named section.
#[test]
fn every_mismatch_is_reported() {
    type Mutation = fn(&mut Pins);
    let cases: &[(&str, Mutation)] = &[
        ("rust pin", |p| p.toolchain_channel = "1.97.0".into()),
        ("rust pin", |p| p.docker_rust.push("1.90.0".into())),
        ("rust pin", |p| p.locked_rust = vec!["1.97.0".into()]),
        ("rust pin", |p| p.locked_rust.push("1.97.0".into())),
        ("rust pin", |p| p.cargo_rust_version = "1.98".into()),
        ("node pin", |p| p.docker_node[1] = "22.0.0".into()),
        ("node pin", |p| p.desktop_node[0] = "26.15.1".into()),
        ("node engine", |p| p.engines_node = ">=25.0.0".into()),
        ("node engine", |p| p.engines_node = "^24".into()),
        ("node engine", |p| {
            p.mise_node = "lts".into();
            p.docker_node = vec!["lts".into()];
            p.desktop_node = vec!["lts".into()];
        }),
        ("pnpm pin", |p| p.package_manager = "pnpm@10.0.0".into()),
        ("pnpm pin", |p| p.package_manager = "npm@10.0.0".into()),
        ("pnpm pin", |p| p.dev_engines.version = "10.0.0".into()),
        ("pnpm pin", |p| p.dev_engines.name = "npm".into()),
        ("pnpm pin", |p| p.docker_pnpm.push("10.0.0".into())),
        ("playwright pin", |p| p.npm_playwright = "1.61.0".into()),
        ("playwright pin", |p| p.npm_playwright = "^1.60.0".into()),
        ("playwright pin", |p| {
            p.docker_playwright.push("1.59.0".into());
        }),
        ("playwright pin", |p| {
            p.desktop_playwright[0] = "1.61.0".into();
        }),
        ("postgres pin", |p| p.test_postgres = "19-alpine".into()),
        ("postgres pin", |p| p.mise_postgres.push("18".into())),
        ("postgres pin", |p| {
            p.compose_postgres[0] = "19-alpine".into()
        }),
        ("abort", |p| p.aborting_profiles.push("release".into())),
        ("npm guard", |p| p.dev_engines.on_fail = None),
        ("npm guard", |p| p.dev_engines.on_fail = Some("warn".into())),
        ("soak", |p| p.pnpm_min_age = "1440".into()),
        ("soak", |p| p.renovate_ages[1] = "1 day".into()),
        ("soak", |p| p.renovate_ages[0] = "3d".into()),
        ("soak", |p| p.pnpm_min_age = "three days".into()),
        ("soak", |p| p.desktop_min_age = "1440".into()),
        ("soak", |p| p.desktop_min_age = "3 days".into()),
        ("digest", |p| {
            p.desktop_by_name_alone.push("node:24-slim".into());
        }),
    ];
    for (want, mutate) in cases {
        let mut pins = good();
        mutate(&mut pins);
        let report = evaluate(&pins);
        assert_eq!(
            report.sections.len(),
            1,
            "{want}: {}",
            report.render_failure()
        );
        assert!(
            report.sections.iter().all(|s| s.heading.contains(want)),
            "{want}: {}",
            report.render_failure()
        );
    }
}

#[test]
fn engine_bound_below_the_pin_passes() {
    let mut pins = good();
    pins.engines_node = ">=20.0.0".into();
    assert!(evaluate(&pins).ok());
}
