//! What belongs to one person of a workspace. A route about such a thing has an audience, and still only the
//! one whose it is gets in: for everybody else of the audience it is not there, whatever their role.

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use zettel_api::AiConversationId;

use super::Sweep;
use super::world::{self, Credential, all_rows};

/// The routes about one thing of one person, each with the parameter that names the thing. The thing of
/// their case belongs to the caller of the case.
const OWN: [(&str, &str); 6] = [
    (
        "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
        "conversation_id",
    ),
    (
        "PATCH /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
        "conversation_id",
    ),
    (
        "DELETE /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
        "conversation_id",
    ),
    (
        "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns",
        "conversation_id",
    ),
    (
        "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}",
        "turn_id",
    ),
    (
        "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}/stop",
        "conversation_id",
    ),
];

/// Whether `op` is about something that only one person of its audience has.
pub(super) fn is_own(op: &str) -> bool {
    OWN.iter().any(|(own, _)| *own == op)
}

/// Everybody else of the audience is told what its person is told about an id that nobody has, to the byte,
/// and no row is different afterwards.
pub(super) async fn check(sweep: &Sweep<'_>) -> Result<()> {
    let Some((_, name)) = OWN.iter().find(|(own, _)| *own == sweep.case.op) else {
        return Ok(());
    };
    let whose = sweep.case.caller.actor(&sweep.world);
    let whose = whose.context("a thing of nobody")?;
    let mut params = sweep.params();
    for (param, value) in &mut params {
        if param == name {
            *value = AiConversationId::generate().0.to_string();
        }
    }
    let call = Credential::cookie(whose).add_to(sweep.call(&params)?);
    let unknown = call.send().await?;
    ensure!(unknown.status == StatusCode::NOT_FOUND, "{unknown:?}");
    let before = all_rows(&sweep.db).await?;
    let others = world::inside(sweep.promise.audience(), &sweep.world);
    let others: Vec<_> = others.into_iter().filter(|it| it.id != whose.id).collect();
    ensure!(others.len() >= 2, "there is nobody else to try it");
    for actor in others {
        let answer = sweep.send_as(&Credential::cookie(actor)).await?;
        let is_unknown = answer.status == StatusCode::NOT_FOUND && answer.body == unknown.body;
        ensure!(
            is_unknown,
            "{} learns of what is not theirs: {answer:?}",
            actor.email
        );
    }
    let after = all_rows(&sweep.db).await?;
    let different: Vec<_> = before
        .symmetric_difference(&after)
        .filter(|row| !is_about_a_program(row))
        .collect();
    ensure!(different.is_empty(), "a row is different: {different:?}");
    Ok(())
}

/// Whether a row is what the server remembers of an attempt by a program. A program that was refused before
/// this check is written down after its answer, whenever that is, and everybody who asks here is a person at a
/// browser, of whom no such line is written.
fn is_about_a_program(row: &str) -> bool {
    row.starts_with("token_activity ")
}

#[test]
fn only_what_is_remembered_of_a_program_is_left_out() {
    assert!(is_about_a_program(
        r#"token_activity {"outcome": "forbidden"}"#
    ));
    assert!(!is_about_a_program(
        r#"ai_turns {"question": "token_activity "}"#
    ));
    assert!(!is_about_a_program(r#"api_tokens {"name": "Script"}"#));
}
