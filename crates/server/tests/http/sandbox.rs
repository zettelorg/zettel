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

/// Whoever asks, and however it is opened.
#[tokio::test]
async fn every_page_for_a_block_is_locked_by_the_server_itself() -> Result<()> {
    let app = App::without_database()?;
    for uri in ["/sandbox/html", "/sandbox/still", "/sandbox/probe"] {
        let shell = app.get(uri).await?;
        assert_eq!(shell.status, StatusCode::OK);

        let policy = policy(&shell)?;
        // Nothing beside scripts: `allow-same-origin` alone would undo all of it.
        assert_eq!(policy["sandbox"], "allow-scripts", "{uri}");
        assert_eq!(policy["default-src"], "'none'", "{uri}");
        assert_eq!(policy["frame-ancestors"], "'self'", "{uri}");
        // No part lets anything in that is not written out in the source.
        let parts = policy.iter().filter(|(name, _)| name.ends_with("-src"));
        for (name, value) in
            parts.filter(|(name, _)| !matches!(&***name, "script-src" | "connect-src"))
        {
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

/// The one that runs none of a source names a single script, which is the one that is in it.
#[tokio::test]
async fn which_scripts_run_is_said_by_the_policy() -> Result<()> {
    let app = App::without_database()?;
    let run = app.get("/sandbox/html").await?;
    assert_eq!(policy(&run)?["script-src"], "'unsafe-inline' 'unsafe-eval'");
    let still = app.get("/sandbox/still").await?;
    assert_eq!(still.body, run.body);
    let page = std::str::from_utf8(&still.body)?;
    let (_, rest) = page.split_once("<script>").context("no script")?;
    let (script, _) = rest.split_once("</script>").context("no end of it")?;
    let hash = BASE64_STANDARD.encode(Sha256::digest(script));
    assert_eq!(policy(&still)?["script-src"], format!("'sha256-{hash}'"));
    for answer in [&run, &still] {
        assert_eq!(policy(answer)?.get("connect-src"), None);
    }
    // A list of films that is written out can name others, which a player would fetch.
    assert_eq!(policy(&still)?.get("media-src"), None);
    // The question to the browser may ask for one thing, which only the list of connections refuses.
    let probe = policy(&app.get("/sandbox/probe").await?)?;
    assert_eq!(probe["connect-src"], "http://localhost:8080/sandbox/html");
    Ok(())
}

/// `'self'` would let the frame go to the API, with the session of the reader.
#[tokio::test]
async fn a_page_of_the_ui_can_frame_those_addresses_only() -> Result<()> {
    let app = App::without_database()?;
    let expected =
        ["html", "still", "probe"].map(|page| format!("http://localhost:8080/sandbox/{page}"));
    for uri in ["/", "/w/family", "/sandbox", "/sandbox/html/more"] {
        let page = policy(&app.get(uri).await?)?;
        assert_eq!(page["frame-src"], expected.join(" "), "{uri}");
        assert_eq!(page["frame-ancestors"], "'none'", "{uri}");
        assert_eq!(page["script-src"], "'self' 'wasm-unsafe-eval'", "{uri}");
    }
    Ok(())
}
