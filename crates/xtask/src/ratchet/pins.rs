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
//! - node: `.mise/config.toml` `[tools].node` ⇔ `Dockerfile` `ARG NODE_VERSION`, and it must
//!   satisfy the `>=` lower bound in `web/package.json` `engines.node`
//! - playwright: `web/package.json` `devDependencies["@playwright/test"]` ⇔ `web/e2e/Dockerfile`
//!   `FROM mcr.microsoft.com/playwright:v…` (the image holds the browsers of one Playwright version,
//!   and another version does not find them)
//! - soak: every `minimumReleaseAge` in `.renovaterc.json5` ⇔ `web/pnpm-workspace.yaml`
//!   `minimumReleaseAge` (minutes) — the supply-chain waiting period must be the same for both
//!   bots that pick up new releases.
//!
//! A missing file or key is a layout error (exit 2), not a pass.

use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};

use crate::repo;
use crate::report::{Report, Section};

const MISE: &str = ".mise/config.toml";
const MISE_LOCK: &str = ".mise/mise.lock";
const CARGO: &str = "Cargo.toml";
const TOOLCHAIN: &str = "rust-toolchain.toml";
const DOCKERFILE: &str = "Dockerfile";
const BROWSER_DOCKERFILE: &str = "web/e2e/Dockerfile";
const PLAYWRIGHT: &str = "@playwright/test";
const PLAYWRIGHT_IMAGE: &str = "mcr.microsoft.com/playwright";
const PACKAGE_JSON: &str = "web/package.json";
const PNPM_WORKSPACE: &str = "web/pnpm-workspace.yaml";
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
    pub(crate) renovate_ages: Vec<String>,
    pub(crate) pnpm_min_age: String,
}

/// `web/package.json` `devEngines.packageManager`: `{ "name", "version", "onFail" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DevEngine {
    pub(crate) name: String,
    pub(crate) version: String,
    /// `None` when the key is absent (npm then defaults to `"error"`, but it must be explicit).
    pub(crate) on_fail: Option<String>,
}

/// The pin-bearing fields of `web/package.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PackageJson {
    pub(crate) package_manager: String,
    pub(crate) engines_node: String,
    pub(crate) dev_engines: DevEngine,
    pub(crate) playwright: String,
}

// ---------------------------------------------------------------------------------------------
// Parsers (pure)
// ---------------------------------------------------------------------------------------------

/// `[tools].<name>` from a mise config: either `name = "1.2.3"` or `name = { version = "1.2.3" }`.
/// The first of `names` present wins (pnpm may be spelled `pnpm` or `npm:pnpm`).
pub(crate) fn mise_tool(text: &str, names: &[&str]) -> Result<String> {
    let doc: toml::Table = toml::from_str(text).with_context(|| format!("cannot parse {MISE}"))?;
    let tools = doc
        .get("tools")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| anyhow!("{MISE} has no [tools] table"))?;
    let (name, value) = names
        .iter()
        .find_map(|name| tools.get(*name).map(|value| (*name, value)))
        .ok_or_else(|| anyhow!("{MISE} [tools] does not pin any of: {}", names.join(", ")))?;
    let version = match value {
        toml::Value::String(version) => Some(version.as_str()),
        toml::Value::Table(table) => table.get("version").and_then(toml::Value::as_str),
        toml::Value::Integer(_)
        | toml::Value::Float(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_)
        | toml::Value::Array(_) => None,
    };
    version.map(str::to_owned).ok_or_else(|| {
        anyhow!(
            "{MISE} [tools].{name} must be a version string or a table with `version = \"...\"`"
        )
    })
}

/// `toolchain.channel` from `rust-toolchain.toml`.
pub(crate) fn toolchain_channel(text: &str) -> Result<String> {
    let doc: toml::Table =
        toml::from_str(text).with_context(|| format!("cannot parse {TOOLCHAIN}"))?;
    doc.get("toolchain")
        .and_then(|t| t.get("channel"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("{TOOLCHAIN} has no `[toolchain] channel = \"...\"`"))
}

/// The version of every `[[tools.rust]]` entry in `.mise/mise.lock` (mise writes one per distinct
/// set of tool options).
pub(crate) fn locked_rust(text: &str) -> Result<Vec<String>> {
    let doc: toml::Table =
        toml::from_str(text).with_context(|| format!("cannot parse {MISE_LOCK}"))?;
    let entries = doc
        .get("tools")
        .and_then(|tools| tools.get("rust"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| anyhow!("{MISE_LOCK} has no [[tools.rust]]"))?;
    entries
        .iter()
        .map(|entry| {
            entry
                .get("version")
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("{MISE_LOCK} has a [[tools.rust]] without a version"))
        })
        .collect()
}

/// `workspace.package.rust-version` from the root `Cargo.toml`.
pub(crate) fn cargo_rust_version(text: &str) -> Result<String> {
    let doc: toml::Table = toml::from_str(text).with_context(|| format!("cannot parse {CARGO}"))?;
    doc.get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("rust-version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("{CARGO} has no `[workspace.package] rust-version = \"...\"`"))
}

/// Every default value of `ARG <name>=<value>` in a Dockerfile (one per stage that declares it).
pub(crate) fn docker_args(text: &str, name: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let rest = strip_prefix_ignore_case(line.trim(), "ARG ")?;
            let (arg, value) = rest.trim().split_once('=')?;
            (arg.trim() == name).then(|| unquote(value.trim()).to_owned())
        })
        .collect()
}

/// The Playwright version of every `FROM` that starts from its image: `v1.60.0-noble` → `1.60.0`.
/// Any other tag is returned whole, so that it shows up as a mismatch.
pub(crate) fn playwright_images(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let mut words = strip_prefix_ignore_case(line.trim(), "FROM ")?.split_whitespace();
            let image = words.find(|word| !word.starts_with("--"))?;
            let tag = image.strip_prefix(PLAYWRIGHT_IMAGE)?.strip_prefix(':')?;
            let version = tag.trim_start_matches('v').split(['-', '@']).next()?;
            Some(version.to_owned())
        })
        .collect()
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| text.get(prefix.len()..))
        .flatten()
}

fn unquote(value: &str) -> &str {
    let quoted = value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')));
    if quoted {
        value.get(1..value.len() - 1).unwrap_or(value)
    } else {
        value
    }
}

/// A top-level (unindented) `key: value` scalar from a simple YAML file, comments stripped.
pub(crate) fn yaml_top_scalar(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?.strip_prefix(':')?;
        let value = rest.split(" #").next().unwrap_or(rest).trim();
        (!value.is_empty()).then(|| unquote(value).to_owned())
    })
}

/// Every quoted `minimumReleaseAge` value in a JSON5 file, ignoring `//` comment lines.
pub(crate) fn renovate_ages(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter_map(|line| {
            let (_, after) = line.split_once("minimumReleaseAge")?;
            let after = after.trim_start_matches(['"', '\'']).trim_start();
            let value = after.strip_prefix(':')?.trim_start();
            Some(leading_string(value).to_owned())
        })
        .collect()
}

/// The contents of the quoted string `value` starts with, or its first bare token when unquoted
/// (so a malformed value is still reported rather than silently skipped).
fn leading_string(value: &str) -> &str {
    let mut chars = value.chars();
    match chars.next() {
        Some(quote @ ('"' | '\'')) => {
            let body = chars.as_str();
            body.find(quote).map_or(body, |end| &body[..end])
        }
        Some(_) | None => value.split([',', ' ', '}']).next().unwrap_or(value),
    }
}

/// `packageManager`, `engines.node`, `devEngines.packageManager` and the Playwright version from
/// `web/package.json`.
pub(crate) fn package_json(text: &str) -> Result<PackageJson> {
    let doc: serde_json::Value =
        serde_json::from_str(text).with_context(|| format!("cannot parse {PACKAGE_JSON}"))?;
    let manager = doc
        .get("packageManager")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| anyhow!("{PACKAGE_JSON} has no \"packageManager\" string"))?;
    let engines = doc
        .get("engines")
        .and_then(|e| e.get("node"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| anyhow!("{PACKAGE_JSON} has no \"engines\": {{ \"node\": ... }}"))?;
    let playwright = doc
        .get("devDependencies")
        .and_then(|packages| packages.get(PLAYWRIGHT))
        .and_then(serde_json::Value::as_str);
    let dev_engines = dev_engine(&doc)?;
    Ok(PackageJson {
        package_manager: manager.to_owned(),
        engines_node: engines.to_owned(),
        dev_engines,
        playwright: playwright
            .ok_or_else(|| anyhow!("{PACKAGE_JSON} has no \"{PLAYWRIGHT}\" in devDependencies"))?
            .to_owned(),
    })
}

/// `devEngines.packageManager` as a single object. The array form (a list of acceptable
/// managers) is rejected: this package accepts exactly one.
fn dev_engine(doc: &serde_json::Value) -> Result<DevEngine> {
    let block = doc
        .get("devEngines")
        .and_then(|d| d.get("packageManager"))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| {
            anyhow!("{PACKAGE_JSON} has no \"devEngines\": {{ \"packageManager\": {{ ... }} }}")
        })?;
    let field = |key: &str| block.get(key).and_then(serde_json::Value::as_str);
    let (Some(name), Some(version)) = (field("name"), field("version")) else {
        bail!("{PACKAGE_JSON} devEngines.packageManager needs string \"name\" and \"version\"");
    };
    Ok(DevEngine {
        name: name.to_owned(),
        version: version.to_owned(),
        on_fail: field("onFail").map(str::to_owned),
    })
}

/// `pnpm@11.22.0+sha512.…` → `11.22.0`. `None` if it does not name pnpm.
pub(crate) fn pnpm_from_package_manager(value: &str) -> Option<&str> {
    let version = value.strip_prefix("pnpm@")?;
    Some(version.split('+').next().unwrap_or(version))
}

/// `1.2.3` → `[1, 2, 3]`. A leading `v` is tolerated; anything else non-numeric is `None`.
pub(crate) fn parse_version(value: &str) -> Option<Vec<u64>> {
    let core = value.trim().trim_start_matches('v');
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// The version in a `>=X.Y.Z` constraint. Other constraint shapes are `None` (not understood).
pub(crate) fn lower_bound(constraint: &str) -> Option<Vec<u64>> {
    parse_version(constraint.trim().strip_prefix(">=")?)
}

/// A renovate duration (`"3 days"`, `"12 hours"`, `"30 minutes"`) in minutes.
pub(crate) fn duration_minutes(value: &str) -> Option<u64> {
    let (amount, unit) = value.trim().split_once(' ')?;
    let amount: u64 = amount.parse().ok()?;
    let per = match unit.trim() {
        "day" | "days" => 24 * 60,
        "hour" | "hours" => 60,
        "minute" | "minutes" => 1,
        _ => return None,
    };
    amount.checked_mul(per)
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
    agreement(
        "node pin(s) disagree",
        &entries,
        "Set .mise/config.toml [tools].node and every Dockerfile ARG NODE_VERSION to the same \
         version in one commit.",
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
    agreement(
        "playwright pin(s) disagree",
        &entries,
        "Set the exact version X.Y.Z in web/package.json and the image tag vX.Y.Z-noble in \
         web/e2e/Dockerfile in one commit. If the image is not published yet, wait for it.",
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
    let pnpm = pins.pnpm_min_age.parse::<u64>().ok();
    let consistent =
        !minutes.is_empty() && minutes.iter().all(|m| Some(*m) == pnpm) && pnpm.is_some();
    if items.is_empty() && !consistent {
        items.extend(
            pins.renovate_ages
                .iter()
                .map(|age| format!("{RENOVATE} minimumReleaseAge = {age:?}")),
        );
        items.push(format!(
            "{PNPM_WORKSPACE} minimumReleaseAge = {} (minutes)",
            pins.pnpm_min_age
        ));
    }
    Section::new(
        "supply-chain soak setting(s) disagree",
        items,
        "Renovate and pnpm must wait the same time before adopting a release: \"3 days\" in \
         .renovaterc.json5 is 4320 in web/pnpm-workspace.yaml (minutes). Make every value match.",
    )
}

/// Decides the outcome. Pure.
pub(crate) fn evaluate(pins: &Pins) -> Report {
    let mut report = Report::new(
        "ratchet pins",
        format!(
            "rust {}, node {}, pnpm {}, playwright {}, soak {} agree everywhere",
            pins.mise_rust, pins.mise_node, pins.mise_pnpm, pins.npm_playwright, pins.pnpm_min_age
        ),
    );
    report.push(rust_section(pins));
    report.push(node_section(pins));
    report.push(engines_section(pins));
    report.push(pnpm_section(pins));
    report.push(playwright_section(pins));
    report.push(npm_guard_section(pins));
    report.push(soak_section(pins));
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

fn collect(root: &Path) -> Result<Pins> {
    let mise = repo::read(root, MISE)?;
    let dockerfile = repo::read(root, DOCKERFILE)?;
    let package = package_json(&repo::read(root, PACKAGE_JSON)?)?;
    let workspace = repo::read(root, PNPM_WORKSPACE)?;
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
        renovate_ages: non_empty(
            renovate_ages(&repo::read(root, RENOVATE)?),
            ".renovaterc.json5 `minimumReleaseAge`",
        )?,
        pnpm_min_age: yaml_top_scalar(&workspace, "minimumReleaseAge")
            .ok_or_else(|| anyhow!("{PNPM_WORKSPACE} has no top-level `minimumReleaseAge:`"))?,
    })
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(&collect(root)?))
}

#[cfg(test)]
#[path = "pins_tests.rs"]
mod tests;
