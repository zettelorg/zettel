//! The page in which a block shows somebody's HTML, and what the pages of the UI may do with it. A header
//! that is gone would let a source act in the name of whoever reads it.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use axum::http::StatusCode;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use sha2::{Digest as _, Sha256};

use crate::support::{Answer, App};

/// The parts of the one policy of an answer, by their names.
fn policy(answer: &Answer) -> Result<BTreeMap<String, String>> {
    let all: Vec<_> = answer
        .headers
        .get_all("content-security-policy")
        .iter()
        .collect();
    let [policy] = all.as_slice() else {
        anyhow::bail!("{} policies", all.len());
    };
    let parts = policy.to_str()?.split(';').map(str::trim);
    let split = |part: &str| {
        let (name, value) = part.split_once(' ').context("a part without a value")?;
        Ok((name.to_owned(), value.to_owned()))
    };
    parts.map(split).collect()
}

const STILL: &str = "/sandbox/still";

/// Whoever asks, and however it is opened.
#[tokio::test]
async fn the_page_for_a_block_is_locked_by_the_server_itself() -> Result<()> {
    let app = App::without_database()?;
    for uri in [STILL] {
        let shell = app.get(uri).await?;
        assert_eq!(shell.status, StatusCode::OK);

        let policy = policy(&shell)?;
        // Nothing beside scripts: `allow-same-origin` alone would undo all of it.
        assert_eq!(policy["sandbox"], "allow-scripts", "{uri}");
        assert_eq!(policy["default-src"], "'none'", "{uri}");
        assert_eq!(policy["frame-ancestors"], "'self'", "{uri}");
        // No part lets anything in that is not written out in the source.
        let parts = policy.iter().filter(|(name, _)| name.ends_with("-src"));
        for (name, value) in parts.filter(|(name, _)| *name != "script-src") {
            for source in value.split(' ') {
                let allowed = ["'none'", "'unsafe-inline'", "data:", "blob:"];
                assert!(allowed.contains(&source), "{uri}: {name} {source}");
            }
        }
        for (name, value) in [
            ("connection-allowlist", "()"),
            ("referrer-policy", "no-referrer"),
            ("cache-control", "no-store"),
            ("x-content-type-options", "nosniff"),
            ("x-dns-prefetch-control", "off"),
            ("content-type", "text/html; charset=utf-8"),
        ] {
            let sent = shell.headers.get(name).context(name)?;
            assert_eq!(sent, value, "{uri}: {name}");
        }
        let permissions = shell
            .headers
            .get("permissions-policy")
            .context("permissions")?;
        for permission in permissions.to_str()?.split(", ") {
            assert!(permission.ends_with("=()"), "{permission}");
        }

        // It is the same for everybody, and says nothing back.
        let asked = format!("{uri}?%3Cscript%3Ealert(1)%3C/script%3E");
        assert_eq!(app.get(&asked).await?.body, shell.body);
    }
    Ok(())
}

/// It names a single script, which is the one that is in it. No source has one with that hash.
#[tokio::test]
async fn no_script_runs_but_the_one_of_the_page_itself() -> Result<()> {
    let app = App::without_database()?;
    let still = app.get(STILL).await?;
    let page = std::str::from_utf8(&still.body)?;
    let (_, rest) = page.split_once("<script>").context("no script")?;
    let (script, _) = rest.split_once("</script>").context("no end of it")?;
    assert!(!rest.contains("<script"), "a second script");
    let hash = BASE64_STANDARD.encode(Sha256::digest(script));
    let policy = policy(&still)?;
    assert_eq!(policy["script-src"], format!("'sha256-{hash}'"));
    // Nothing that a page asks for by itself, and no list of films, which can name others to fetch.
    for part in ["connect-src", "media-src", "frame-src", "object-src"] {
        assert_eq!(policy.get(part), None, "{part}");
    }
    Ok(())
}

/// `'self'` would let the frame go to the API, with the session of the reader. And no other address under
/// `/sandbox/` is a page with a policy of its own: an answer that let scripts of a source run would be one.
#[tokio::test]
async fn a_page_of_the_ui_can_frame_that_address_only() -> Result<()> {
    let app = App::without_database()?;
    let others = [
        "/sandbox",
        "/sandbox/html",
        "/sandbox/probe",
        "/sandbox/still/more",
    ];
    // A page of a public link is a page of the UI like any other: a visitor's browser may frame what a
    // member's may, and nothing else.
    let secret = "ab".repeat(32);
    let visited = [
        format!("/shared/{secret}"),
        format!("/shared/{secret}/0197a2bc-0000-7000-8000-000000000001"),
    ];
    let app_page = policy(&app.get("/").await?)?;
    let uris = ["/", "/w/family"].into_iter().chain(others);
    for uri in uris.chain(visited.iter().map(String::as_str)) {
        let page = policy(&app.get(uri).await?)?;
        assert_eq!(
            page["frame-src"], "http://localhost:8080/sandbox/still",
            "{uri}"
        );
        assert_eq!(page["frame-ancestors"], "'none'", "{uri}");
        assert_eq!(page["script-src"], "'self' 'wasm-unsafe-eval'", "{uri}");
        assert_eq!(page.get("sandbox"), None, "{uri}");
        assert_eq!(page, app_page, "{uri}");
    }
    Ok(())
}
