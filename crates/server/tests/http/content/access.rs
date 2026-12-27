//! Every route about the text of a page, with people who may read it, edit it or do neither, and with programs.

use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, TokenScope};

use super::support::{Stage, append, until};

/// `None`: it is done.
type Outcome = Option<(u16, ApiErrorCode)>;

const HIDDEN: Outcome = Some((404, ApiErrorCode::NotFound));
const FORBIDDEN: Outcome = Some((403, ApiErrorCode::Forbidden));
const TRASHED: Outcome = Some((409, ApiErrorCode::PageTrashed));

fn reads() -> Vec<(Method, &'static str, Value)> {
    vec![
        (Method::GET, "/body", Value::Null),
        (Method::GET, "/markdown", Value::Null),
        (Method::GET, "/backlinks", Value::Null),
    ]
}

fn writes() -> Vec<(Method, &'static str, Value)> {
    vec![
        (
            Method::PUT,
            "/body",
            json!({ "mode": "append", "blocks": [] }),
        ),
        (
            Method::PUT,
            "/markdown",
            json!({ "mode": "append", "markdown": "x" }),
        ),
    ]
}

#[tokio::test]
async fn who_may_read_and_who_may_write() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    for (who, page, read, write) in [
        (&a.member, pages.child, None, None),
        // They may comment, and that is not to edit.
        (&a.guest, pages.extended, None, FORBIDDEN),
        (&a.guest, pages.child, HIDDEN, HIDDEN),
        // The member's own, and the owner of the workspace learns nothing.
        (&a.owner, pages.restricted, HIDDEN, HIDDEN),
        (&a.owner, pages.trashed, None, TRASHED),
        (&stage.world.outsider, pages.child, HIDDEN, HIDDEN),
    ] {
        for (expected, asked) in [(read, reads()), (write, writes())] {
            for (method, rest, body) in asked {
                let answer = stage.ask(who, method.clone(), (page, rest), body).await?;
                let refused = (!answer.status.is_success())
                    .then(|| answer.refused_as())
                    .transpose()?;
                assert_eq!(refused, expected, "{} {method} {rest}", who.email);
            }
        }
    }
    stage.close().await
}

#[tokio::test]
async fn how_far_a_program_gets() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    for (scope, write) in [(TokenScope::Read, FORBIDDEN), (TokenScope::Write, None)] {
        let everywhere = a.api_token(&stage.db, &a.member, scope).await?;
        let team = pages.team.id;
        let confined = a.space_token(&stage.db, &a.member, scope, team).await?;
        for (secret, page, read, write) in [
            (&everywhere, pages.child, None, write),
            (&everywhere, pages.diary, None, write),
            (&confined, pages.child, None, write),
            // In another space, and one that stands alone in this one.
            (&confined, pages.diary, HIDDEN, write.or(HIDDEN)),
            (&confined, pages.restricted, HIDDEN, write.or(HIDDEN)),
        ] {
            for (expected, asked) in [(read, reads()), (write, writes())] {
                for (method, rest, body) in asked {
                    let answer = stage.ask_with(secret, method, (page, rest), body).await?;
                    let refused = (!answer.status.is_success())
                        .then(|| answer.refused_as())
                        .transpose()?;
                    assert_eq!(refused, expected, "{scope:?} {rest}");
                }
            }
        }
        // To recover a page takes a person at a browser, whatever the token.
        let body = json!({ "from": null });
        let at = (stage.bodies.damaged, "/body/recover");
        let answer = stage.ask_with(&everywhere, Method::POST, at, body).await?;
        assert_eq!(answer.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    stage.close().await
}

/// A program must not be able to choose that its owner never reads what it did.
#[tokio::test]
async fn whoever_hangs_up_has_written_all_the_same_and_it_is_written_down() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.restricted);
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    // Until some are written although nobody waited. When that is depends on the machine, so each is left at
    // another part of the time that the last answer took.
    let (mut answers, mut number) = (0, 0);
    let mut usual = Duration::from_millis(150);
    while number < 40 || stage.lines(page).await?.len() <= answers {
        let write = append(&format!("Line {number}."));
        let write = stage.ask_with(&secret, Method::PUT, (page, "/markdown"), write);
        let began = Instant::now();
        if tokio::time::timeout(usual * (number % 24) / 20, write)
            .await
            .is_ok()
        {
            answers += 1;
            usual = began.elapsed();
        }
        number += 1;
        ensure!(
            number < 200,
            "{answers} were answered, and all others came to nothing"
        );
    }
    let done =
        "SELECT id::text FROM token_activity WHERE operation = 'write_page' AND outcome = 'done'";
    until(async || {
        let there = stage.lines(page).await?.len();
        Ok(stage.db.texts(done, &[]).await?.len() == there)
    })
    .await?;
    stage.close().await
}
