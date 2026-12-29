//! `ratchet pins`: every copy of a toolchain pin must agree.
//!
//! Versions are written down in more than one place because different tools read different files.
//! Nothing but this gate stops them drifting apart, and a drift is invisible until the one
//! environment reading the stale copy (the Docker build, a contributor without mise) breaks.
//!
//! - rust: `.mise/config.toml` `[tools].rust` ⇔ `.mise/mise.lock` `[[tools.rust]]` ⇔
//!   `rust-toolchain.toml` `toolchain.channel` ⇔ `Cargo.toml` `[workspace.package].rust-version`
//!   (what clippy and cargo take as the oldest supported compiler; nothing older is ever tested)
//!   ⇔ `Dockerfile` `ARG RUST_VERSION`
//! - pnpm: `.mise/config.toml` `[tools].pnpm` ⇔ `web/package.json` `packageManager` ⇔
//!   `web/package.json` `devEngines.packageManager` (which must also say `"onFail": "error"`, so
//!   npm refuses to run in web/) ⇔ `Dockerfile` `ARG PNPM_VERSION`
//! - node: `.mise/config.toml` `[tools].node` ⇔ `Dockerfile` `ARG NODE_VERSION` ⇔
//!   `desktop/e2e/Dockerfile` `ARG NODE_VERSION`, and it must satisfy the `>=` lower bound in
//!   `web/package.json` `engines.node`
//! - playwright: `web/package.json` `devDependencies["@playwright/test"]` ⇔ `web/e2e/Dockerfile`
//!   `FROM mcr.microsoft.com/playwright:v…` (the image holds the browsers of one Playwright version,
//!   and another version does not find them) ⇔ the same line of `desktop/e2e/Dockerfile`
//! - digest: every image that `desktop/e2e/Dockerfile` starts from is named with its digest. The packages
//!   of a release for Linux are built in there, and a tag is a name that can be given to another image.
//! - `desktop/package.json` is not read here: `desktop/tooling/package.test.ts` compares its pnpm, its
//!   node and every package that it shares with `web/package.json`, Playwright among them
//! - postgres: `crates/test-support/src/container.rs` `POSTGRES_TAG` (tests and the scripts of CI) ⇔
//!   `.mise/config.toml` `postgres:…` (the task `dev:db`) ⇔ `compose.yaml` `postgres:…` (what people run)
//! - panic: no profile in `Cargo.toml` or `.cargo/config.toml` says `panic = "abort"`. The document engine
//!   and the stemmer panic on some input, and the server catches that: with `abort`, one page would end it.
//! - soak: every `minimumReleaseAge` in `.renovaterc.json5` ⇔ `web/pnpm-workspace.yaml`
//!   `minimumReleaseAge` (minutes) ⇔ `desktop/pnpm-workspace.yaml`: the supply-chain waiting period
//!   must be the same for the bots that pick up new releases.
//!
//! A missing file or key is a layout error (exit 2), not a pass.

use std::path::Path;

use anyhow::{Result, anyhow, bail};

use super::pin_parsers::{
    CARGO, CARGO_CONFIG, COMPOSE, DevEngine, MISE, MISE_LOCK, PACKAGE_JSON, PLAYWRIGHT,
    PLAYWRIGHT_IMAGE, TEST_CONTAINER, TOOLCHAIN, aborting_profiles, cargo_rust_version,
    docker_args, duration_minutes, images_by_name_alone, locked_rust, lower_bound, mise_tool,
    package_json, parse_version, playwright_images, pnpm_from_package_manager, postgres_images,
    postgres_tag, renovate_ages, toolchain_channel, yaml_top_scalar,
};
use crate::repo;
use crate::report::{Report, Section};

const DOCKERFILE: &str = "Dockerfile";
const BROWSER_DOCKERFILE: &str = "web/e2e/Dockerfile";
const PNPM_WORKSPACE: &str = "web/pnpm-workspace.yaml";
/// The image in which the desktop app is started for its tests, and the settings of pnpm for it.
const DESKTOP_DOCKERFILE: &str = "desktop/e2e/Dockerfile";
const DESKTOP_WORKSPACE: &str = "desktop/pnpm-workspace.yaml";
const RENOVATE: &str = ".renovaterc.json5";

/// Every pinned value, as found. Built by [`collect`], judged by [`evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pins {
    pub(crate) mise_rust: String,
    pub(crate) locked_rust: Vec<String>,
    pub(crate) toolchain_channel: String,
    pub(crate) cargo_rust_version: String,
    pub(crate) docker_rust: Vec<String>,
    pub(crate) mise_node: String,
    pub(crate) docker_node: Vec<String>,
    pub(crate) engines_node: String,
    pub(crate) mise_pnpm: String,
    pub(crate) package_manager: String,
    pub(crate) dev_engines: DevEngine,
    pub(crate) docker_pnpm: Vec<String>,
    pub(crate) npm_playwright: String,
    pub(crate) docker_playwright: Vec<String>,
    pub(crate) test_postgres: String,
    pub(crate) mise_postgres: Vec<String>,
    pub(crate) compose_postgres: Vec<String>,
    pub(crate) aborting_profiles: Vec<String>,
    pub(crate) renovate_ages: Vec<String>,
    pub(crate) pnpm_min_age: String,
    pub(crate) desktop_node: Vec<String>,
    pub(crate) desktop_playwright: Vec<String>,
    pub(crate) desktop_min_age: String,
    /// The images that the Dockerfile of the desktop app starts from without a digest.
    pub(crate) desktop_by_name_alone: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Evaluation (pure)
// ---------------------------------------------------------------------------------------------

/// A section listing every location when the values disagree; empty when they all agree.
fn agreement(heading: &str, entries: &[(String, String)], advice: &str) -> Section {
    let first = entries.first().map(|(_, value)| value);
    let disagree = entries.iter().any(|(_, value)| Some(value) != first);
    let items = if disagree {
        entries
            .iter()
            .map(|(place, value)| format!("{place} = {value}"))
            .collect()
    } else {
        Vec::new()
    };
    Section::new(heading, items, advice)
}

fn located(place: &str, values: &[String]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|value| (place.to_owned(), value.clone()))
        .collect()
}

fn rust_section(pins: &Pins) -> Section {
    let mut entries = vec![
        (format!("{MISE} [tools].rust"), pins.mise_rust.clone()),
        (
            format!("{TOOLCHAIN} toolchain.channel"),
            pins.toolchain_channel.clone(),
        ),
        (
            format!("{CARGO} [workspace.package].rust-version"),
            pins.cargo_rust_version.clone(),
        ),
    ];
    entries.extend(located(
        &format!("{MISE_LOCK} [[tools.rust]]"),
        &pins.locked_rust,
    ));
    entries.extend(located(
        &format!("{DOCKERFILE} ARG RUST_VERSION"),
        &pins.docker_rust,
    ));
    agreement(
        "rust pin(s) disagree",
        &entries,
        "Set every location above to the same Rust version in one commit (mise installs from \
         .mise/config.toml, rustup reads rust-toolchain.toml, the image build reads the Dockerfile). \
         `mise lock` rewrites .mise/mise.lock.",
    )
}

fn node_section(pins: &Pins) -> Section {
    let mut entries = vec![(format!("{MISE} [tools].node"), pins.mise_node.clone())];
    entries.extend(located(
        &format!("{DOCKERFILE} ARG NODE_VERSION"),
        &pins.docker_node,
    ));
    entries.extend(located(
        &format!("{DESKTOP_DOCKERFILE} ARG NODE_VERSION"),
        &pins.desktop_node,
    ));
    agreement(
        "node pin(s) disagree",
        &entries,
        "Set .mise/config.toml [tools].node and every ARG NODE_VERSION of Dockerfile and of \
         desktop/e2e/Dockerfile to the same version in one commit.",
    )
}

fn engines_section(pins: &Pins) -> Section {
    let place = format!("{PACKAGE_JSON} engines.node = {}", pins.engines_node);
    let item = match (
        lower_bound(&pins.engines_node),
        parse_version(&pins.mise_node),
    ) {
        (None, _) => Some(format!("{place} (not a `>=X.Y.Z` constraint)")),
        (Some(_), None) => Some(format!(
            "{MISE} [tools].node = {} (not X.Y.Z)",
            pins.mise_node
        )),
        (Some(bound), Some(node)) if node < bound => Some(format!(
            "{place} but {MISE} [tools].node = {}",
            pins.mise_node
        )),
        (Some(_), Some(_)) => None,
    };
    Section::new(
        "node engine constraint(s) not satisfied by the pinned node",
        item.into_iter().collect(),
        "Write engines.node as `>=X.Y.Z` with X.Y.Z at or below the mise node pin; when bumping node, \
         raise the lower bound in the same commit.",
    )
}

fn pnpm_section(pins: &Pins) -> Section {
    let from_package = pnpm_from_package_manager(&pins.package_manager).map_or_else(
        || format!("{} (not pnpm@X.Y.Z)", pins.package_manager),
        str::to_owned,
    );
    let engine = &pins.dev_engines;
    let from_dev_engines = if engine.name == "pnpm" {
        engine.version.clone()
    } else {
        format!("{}@{} (not pnpm)", engine.name, engine.version)
    };
    let mut entries = vec![
        (format!("{MISE} [tools].pnpm"), pins.mise_pnpm.clone()),
        (format!("{PACKAGE_JSON} packageManager"), from_package),
        (
            format!("{PACKAGE_JSON} devEngines.packageManager"),
            from_dev_engines,
        ),
    ];
    entries.extend(located(
        &format!("{DOCKERFILE} ARG PNPM_VERSION"),
        &pins.docker_pnpm,
    ));
    agreement(
        "pnpm pin(s) disagree",
        &entries,
        "Set .mise/config.toml [tools].pnpm, web/package.json \"packageManager\": \"pnpm@X.Y.Z\" \
         and devEngines.packageManager.version, and every Dockerfile ARG PNPM_VERSION to the same \
         version in one commit.",
    )
}

fn playwright_section(pins: &Pins) -> Section {
    let mut entries = vec![(
        format!("{PACKAGE_JSON} {PLAYWRIGHT}"),
        pins.npm_playwright.clone(),
    )];
    entries.extend(located(
        &format!("{BROWSER_DOCKERFILE} FROM {PLAYWRIGHT_IMAGE}"),
        &pins.docker_playwright,
    ));
    entries.extend(located(
        &format!("{DESKTOP_DOCKERFILE} FROM {PLAYWRIGHT_IMAGE}"),
        &pins.desktop_playwright,
    ));
    agreement(
        "playwright pin(s) disagree",
        &entries,
        "Set the exact version X.Y.Z in web/package.json and in desktop/package.json, and the image \
         tag vX.Y.Z-noble in web/e2e/Dockerfile and in desktop/e2e/Dockerfile, in one commit. If the \
         image is not published yet, wait for it.",
    )
}

fn postgres_section(pins: &Pins) -> Section {
    let mut entries = vec![(
        format!("{TEST_CONTAINER} POSTGRES_TAG"),
        pins.test_postgres.clone(),
    )];
    entries.extend(located(&format!("{MISE} postgres"), &pins.mise_postgres));
    entries.extend(located(
        &format!("{COMPOSE} postgres"),
        &pins.compose_postgres,
    ));
    agreement(
        "postgres pin(s) disagree",
        &entries,
        "Development, tests and people run the same Postgres: set POSTGRES_TAG, the image of \
         `dev:db` and the one in compose.yaml to the same tag in one commit. People get to a new \
         major version by a backup (docs/backup.md).",
    )
}

fn panic_section(pins: &Pins) -> Section {
    let profiles = pins.aborting_profiles.iter();
    Section::new(
        "profile(s) that abort on a panic",
        profiles.map(|name| format!("[profile.{name}]")).collect(),
        "Take out `panic = \"abort\"`: the server catches panics of the document engine and of the \
         stemmer, and would otherwise end with everybody's pages because of one of them.",
    )
}

fn npm_guard_section(pins: &Pins) -> Section {
    let on_fail = pins.dev_engines.on_fail.as_deref();
    let items = if on_fail == Some("error") {
        Vec::new()
    } else {
        vec![format!(
            "{PACKAGE_JSON} devEngines.packageManager.onFail = {on_fail:?}"
        )]
    };
    Section::new(
        "npm guard in web/package.json is not enforced",
        items,
        "Set devEngines.packageManager.onFail to \"error\" so `npm install` in web/ fails instead \
         of writing a package-lock.json next to pnpm-lock.yaml.",
    )
}

fn soak_section(pins: &Pins) -> Section {
    let mut items: Vec<String> = pins
        .renovate_ages
        .iter()
        .filter(|age| duration_minutes(age).is_none())
        .map(|age| format!("{RENOVATE} minimumReleaseAge = {age:?} (not \"N days|hours|minutes\")"))
        .collect();
    let minutes: Vec<u64> = pins
        .renovate_ages
        .iter()
        .filter_map(|age| duration_minutes(age))
        .collect();
    let workspaces = [
        (PNPM_WORKSPACE, &pins.pnpm_min_age),
        (DESKTOP_WORKSPACE, &pins.desktop_min_age),
    ];
    let waited = |wanted: u64| {
        let same = |age: &String| age.parse::<u64>().ok() == Some(wanted);
        minutes.iter().all(|m| *m == wanted) && workspaces.iter().all(|(_, age)| same(age))
    };
    let consistent = minutes.first().is_some_and(|first| waited(*first));
    if items.is_empty() && !consistent {
        items.extend(
            pins.renovate_ages
                .iter()
                .map(|age| format!("{RENOVATE} minimumReleaseAge = {age:?}")),
        );
        items.extend(
            workspaces
                .iter()
                .map(|(file, age)| format!("{file} minimumReleaseAge = {age} (minutes)")),
        );
    }
    Section::new(
        "supply-chain soak setting(s) disagree",
        items,
        "Renovate and pnpm must wait the same time before adopting a release: \"3 days\" in \
         .renovaterc.json5 is 4320 in web/pnpm-workspace.yaml and in desktop/pnpm-workspace.yaml \
         (minutes). Make every value match.",
    )
}

fn digest_section(pins: &Pins) -> Section {
    let images = pins.desktop_by_name_alone.iter();
    Section::new(
        "image(s) without a digest",
        images
            .map(|image| format!("{DESKTOP_DOCKERFILE} FROM {image}"))
            .collect(),
        "Write `@sha256:…` after the tag (`docker buildx imagetools inspect <image>:<tag>` prints it): \
         the packages of a release for Linux are built in this image, and a tag alone is whatever \
         its owner gives that name tomorrow.",
    )
}

/// Decides the outcome. Pure.
pub(crate) fn evaluate(pins: &Pins) -> Report {
    let mut report = Report::new(
        "ratchet pins",
        format!(
            "rust {}, node {}, pnpm {}, playwright {}, postgres {}, soak {} agree everywhere",
            pins.mise_rust,
            pins.mise_node,
            pins.mise_pnpm,
            pins.npm_playwright,
            pins.test_postgres,
            pins.pnpm_min_age
        ),
    );
    report.push(rust_section(pins));
    report.push(node_section(pins));
    report.push(engines_section(pins));
    report.push(pnpm_section(pins));
    report.push(playwright_section(pins));
    report.push(postgres_section(pins));
    report.push(panic_section(pins));
    report.push(npm_guard_section(pins));
    report.push(soak_section(pins));
    report.push(digest_section(pins));
    report
}

// ---------------------------------------------------------------------------------------------
// Collection (I/O)
// ---------------------------------------------------------------------------------------------

fn non_empty(values: Vec<String>, what: &str) -> Result<Vec<String>> {
    if values.is_empty() {
        bail!("{what} not found");
    }
    Ok(values)
}

/// How long pnpm waits before it takes a release, as the settings at `file` say it.
fn min_age(root: &Path, file: &str) -> Result<String> {
    yaml_top_scalar(&repo::read(root, file)?, "minimumReleaseAge")
        .ok_or_else(|| anyhow!("{file} has no top-level `minimumReleaseAge:`"))
}

fn collect(root: &Path) -> Result<Pins> {
    let mise = repo::read(root, MISE)?;
    let dockerfile = repo::read(root, DOCKERFILE)?;
    let package = package_json(&repo::read(root, PACKAGE_JSON)?)?;
    let desktop = repo::read(root, DESKTOP_DOCKERFILE)?;
    Ok(Pins {
        mise_rust: mise_tool(&mise, &["rust"])?,
        locked_rust: non_empty(
            locked_rust(&repo::read(root, MISE_LOCK)?)?,
            ".mise/mise.lock `[[tools.rust]]`",
        )?,
        toolchain_channel: toolchain_channel(&repo::read(root, TOOLCHAIN)?)?,
        cargo_rust_version: cargo_rust_version(&repo::read(root, CARGO)?)?,
        docker_rust: non_empty(
            docker_args(&dockerfile, "RUST_VERSION"),
            "Dockerfile `ARG RUST_VERSION=...`",
        )?,
        mise_node: mise_tool(&mise, &["node"])?,
        docker_node: non_empty(
            docker_args(&dockerfile, "NODE_VERSION"),
            "Dockerfile `ARG NODE_VERSION=...`",
        )?,
        engines_node: package.engines_node,
        mise_pnpm: mise_tool(&mise, &["pnpm", "npm:pnpm", "aqua:pnpm/pnpm"])?,
        package_manager: package.package_manager,
        dev_engines: package.dev_engines,
        docker_pnpm: non_empty(
            docker_args(&dockerfile, "PNPM_VERSION"),
            "Dockerfile `ARG PNPM_VERSION=...`",
        )?,
        npm_playwright: package.playwright,
        docker_playwright: non_empty(
            playwright_images(&repo::read(root, BROWSER_DOCKERFILE)?),
            "web/e2e/Dockerfile `FROM mcr.microsoft.com/playwright:v...`",
        )?,
        test_postgres: postgres_tag(&repo::read(root, TEST_CONTAINER)?)?,
        mise_postgres: non_empty(
            postgres_images(&mise),
            ".mise/config.toml `postgres:...` in a task",
        )?,
        compose_postgres: non_empty(
            postgres_images(&repo::read(root, COMPOSE)?),
            "compose.yaml `image: postgres:...`",
        )?,
        aborting_profiles: [CARGO, CARGO_CONFIG]
            .map(|file| aborting_profiles(&repo::read(root, file)?))
            .into_iter()
            .collect::<Result<Vec<_>>>()?
            .concat(),
        renovate_ages: non_empty(
            renovate_ages(&repo::read(root, RENOVATE)?),
            ".renovaterc.json5 `minimumReleaseAge`",
        )?,
        pnpm_min_age: min_age(root, PNPM_WORKSPACE)?,
        desktop_node: non_empty(
            docker_args(&desktop, "NODE_VERSION"),
            "desktop/e2e/Dockerfile `ARG NODE_VERSION=...`",
        )?,
        desktop_playwright: non_empty(
            playwright_images(&desktop),
            "desktop/e2e/Dockerfile `FROM mcr.microsoft.com/playwright:v...`",
        )?,
        desktop_min_age: min_age(root, DESKTOP_WORKSPACE)?,
        desktop_by_name_alone: images_by_name_alone(&desktop),
    })
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(&collect(root)?))
}

#[cfg(test)]
#[path = "pins_tests.rs"]
mod tests;
