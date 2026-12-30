//! `/Groups`.

use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;
use zettel_db::sso::{ScimGroupChange, ScimMembers, ScimWanted};

use super::answer::{self, Scim, ScimError};
use super::patch::Members;
use super::resource::{GroupIn, NO_NAME, read};
use super::{Caller, Id, Part, Sent, follow, patch};
use crate::AppState;

/// An id that is none is nobody's, so it adds nobody and takes nobody out.
fn ids(ids: Vec<String>) -> Vec<Uuid> {
    ids.iter()
        .filter_map(|id| Uuid::try_parse(id).ok())
        .collect()
}

fn steps(members: Vec<Members>) -> Vec<ScimMembers> {
    let steps = members.into_iter().map(|step| match step {
        Members::Add(some) => ScimMembers::Add(ids(some)),
        Members::Remove(some) => ScimMembers::Remove(ids(some)),
        Members::Are(all) => ScimMembers::Are(ids(all)),
    });
    steps.collect()
}

/// A group that is sent as a whole. Without a list of members they stay as they are: authentik sends them one by one.
fn whole(sent: GroupIn) -> Result<ScimGroupChange, ScimError> {
    let (external_id, name) = (sent.known_as()?, sent.called()?);
    let members = sent.members.into_iter();
    let members = members.map(|all| Members::Are(all.into_iter().map(|it| it.value).collect()));
    Ok(ScimGroupChange {
        external_id,
        name,
        members: steps(members.collect()),
    })
}

pub(super) async fn list(
    State(state): State<AppState>,
    caller: Caller,
    parts: Parts,
) -> Result<Scim, ScimError> {
    let Part { wanted, range } = Part::of(&parts, "displayname")?;
    let page = state.db().scim_groups(&caller.list, &wanted, range).await?;
    Ok(answer::list(&page, range.0, |it| answer::group(&state, it)))
}

pub(super) async fn one(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
) -> Result<Scim, ScimError> {
    let mut page = state
        .db()
        .scim_groups(&caller.list, &ScimWanted::Id(id), (0, 1))
        .await?;
    let group = page.items.pop().ok_or_else(ScimError::not_found)?;
    Ok(Scim(StatusCode::OK, answer::group(&state, &group)))
}

pub(super) async fn add(
    State(state): State<AppState>,
    caller: Caller,
    Sent(body): Sent,
) -> Result<Response, ScimError> {
    let sent = whole(read(body)?)?;
    if sent.name.is_none() {
        return Err(NO_NAME.into());
    }
    let group = state.db().add_scim_group(&caller.list, &sent).await?;
    follow::soon(&state);
    let place = answer::address(&state, "Groups", group.id);
    let mut response = Scim(StatusCode::CREATED, answer::group(&state, &group)).into_response();
    if let Ok(place) = HeaderValue::try_from(place) {
        response.headers_mut().insert(header::LOCATION, place);
    }
    Ok(response)
}

pub(super) async fn put(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
    Sent(body): Sent,
) -> Result<Scim, ScimError> {
    let sent = whole(read(body)?)?;
    let group = state
        .db()
        .change_scim_group(&caller.list, id, &sent)
        .await?;
    follow::soon(&state);
    Ok(Scim(StatusCode::OK, answer::group(&state, &group)))
}

/// Answers with nothing: a group can have thousands of members, and one comes or goes.
pub(super) async fn patch(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
    Sent(body): Sent,
) -> Result<StatusCode, ScimError> {
    let sent = patch::of_group(body)?;
    let called = GroupIn {
        externalid: sent.externalid,
        displayname: sent.displayname,
        members: None,
    };
    let change = ScimGroupChange {
        external_id: called.known_as()?,
        name: called.called()?,
        members: steps(sent.members),
    };
    state
        .db()
        .change_scim_group(&caller.list, id, &change)
        .await?;
    follow::soon(&state);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
) -> Result<StatusCode, ScimError> {
    state.db().delete_scim_group(&caller.list, id).await?;
    follow::soon(&state);
    Ok(StatusCode::NO_CONTENT)
}
