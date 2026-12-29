//! Reads the pins out of the files that hold them, for `ratchet pins`. Pure: text in, versions out.

use anyhow::{Context as _, Result, anyhow, bail};

pub(super) const TEST_CONTAINER: &str = "crates/test-support/src/container.rs";
pub(super) const MISE: &str = ".mise/config.toml";
pub(super) const MISE_LOCK: &str = ".mise/mise.lock";
pub(super) const CARGO: &str = "Cargo.toml";
pub(super) const CARGO_CONFIG: &str = ".cargo/config.toml";
pub(super) const COMPOSE: &str = "compose.yaml";
pub(super) const TOOLCHAIN: &str = "rust-toolchain.toml";
pub(super) const PLAYWRIGHT: &str = "@playwright/test";
pub(super) const PLAYWRIGHT_IMAGE: &str = "mcr.microsoft.com/playwright";
pub(super) const PACKAGE_JSON: &str = "web/package.json";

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
/// The profiles in a manifest or a configuration of cargo that end the program when something panics.
pub(crate) fn aborting_profiles(text: &str) -> Result<Vec<String>> {
    let doc: toml::Table = toml::from_str(text).context("cannot read the profiles of cargo")?;
    let profiles = doc.get("profile").and_then(toml::Value::as_table);
    Ok(profiles
        .into_iter()
        .flatten()
        .filter(|(_, profile)| profile.get("panic").and_then(toml::Value::as_str) == Some("abort"))
        .map(|(name, _)| name.clone())
        .collect())
}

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

/// Every image that a `FROM` starts from by a name alone, without `@sha256:` and the 64 digits of the
/// image itself. A stage of the same file is no image, and neither is `scratch`.
pub(crate) fn images_by_name_alone(text: &str) -> Vec<String> {
    let mut stages: Vec<String> = Vec::new();
    let mut found = Vec::new();
    for line in text.lines() {
        let Some(rest) = strip_prefix_ignore_case(line.trim(), "FROM ") else {
            continue;
        };
        let mut words = rest
            .split_whitespace()
            .filter(|word| !word.starts_with("--"));
        let Some(image) = words.next() else { continue };
        let local = image == "scratch" || stages.iter().any(|stage| stage == image);
        if !local && !has_digest(image) {
            found.push(image.to_owned());
        }
        // `AS <name>`, in either case.
        stages.extend(words.nth(1).map(str::to_owned));
    }
    found
}

fn has_digest(image: &str) -> bool {
    image
        .rsplit_once("@sha256:")
        .is_some_and(|(_, digest)| digest.len() == 64 && digest.chars().all(is_lower_hex))
}

fn is_lower_hex(digit: char) -> bool {
    matches!(digit, '0'..='9' | 'a'..='f')
}

/// `POSTGRES_TAG` in the test harness, which the scripts that start a Postgres read as well.
pub(crate) fn postgres_tag(text: &str) -> Result<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("pub const POSTGRES_TAG: &str = "))
        .and_then(|value| value.strip_suffix(';'))
        .map(|value| unquote(value).to_owned())
        .ok_or_else(|| anyhow!("{TEST_CONTAINER} has no `pub const POSTGRES_TAG: &str = \"...\";`"))
}

/// The tag of every `postgres:<tag>` image outside a comment, as in `docker run postgres:18-alpine`.
pub(crate) fn postgres_images(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .filter_map(|word| word.trim_matches(['"', '\'']).strip_prefix("postgres:"))
        // The address of a database.
        .filter(|tag| !tag.starts_with("//"))
        .map(str::to_owned)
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
