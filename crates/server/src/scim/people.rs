//! `/Users`.

use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;
use zettel_db::sso::{ScimPersonChange, ScimWanted};

use super::answer::{self, Scim, ScimError};
use super::resource::{NO_SUBJECT, PersonIn, PersonParts, read};
use super::{Caller, Id, Part, Sent, follow, patch};
use crate::AppState;

impl From<PersonParts> for ScimPersonChange {
    fn from(parts: PersonParts) -> Self {
        Self {
            subject: parts.subject,
            user_name: parts.user_name,
            name: parts.name,
            email: parts.email,
            is_active: parts.is_active,
        }
    }
}

pub(super) async fn list(
    State(state): State<AppState>,
    caller: Caller,
    parts: Parts,
) -> Result<Scim, ScimError> {
    let Part { wanted, range } = Part::of(&parts, "username")?;
    let page = state.db().scim_people(&caller.list, &wanted, range).await?;
    Ok(answer::list(&page, range.0, |it| {
        answer::person(&state, it)
    }))
}

pub(super) async fn one(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
) -> Result<Scim, ScimError> {
    let mut page = state
        .db()
        .scim_people(&caller.list, &ScimWanted::Id(id), (0, 1))
        .await?;
    let person = page.items.pop().ok_or_else(ScimError::not_found)?;
    Ok(Scim(StatusCode::OK, answer::person(&state, &person)))
}

/// Somebody who is on the list already changes, and this is answered as if they were new: a provider that has forgotten
/// its ids here finds them again.
pub(super) async fn add(
    State(state): State<AppState>,
    caller: Caller,
    Sent(body): Sent,
) -> Result<Response, ScimError> {
    let sent = read::<PersonIn>(body)?.parts()?;
    if sent.subject.is_none() {
        return Err(NO_SUBJECT.into());
    }
    let person = state
        .db()
        .add_scim_person(&caller.list, &sent.into())
        .await?;
    follow::soon(&state);
    let place = answer::address(&state, "Users", person.id);
    let mut response = Scim(StatusCode::CREATED, answer::person(&state, &person)).into_response();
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
    let sent = read::<PersonIn>(body)?.parts()?;
    change(&state, &caller, id, sent.into()).await
}

pub(super) async fn patch(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
    Sent(body): Sent,
) -> Result<Scim, ScimError> {
    let sent = patch::of_person(body)?.parts()?;
    change(&state, &caller, id, sent.into()).await
}

/// What is not sent stays as it is, also with `PUT`: a mapping that leaves something out must not take it from people.
async fn change(
    state: &AppState,
    caller: &Caller,
    id: Uuid,
    change: ScimPersonChange,
) -> Result<Scim, ScimError> {
    let person = state
        .db()
        .change_scim_person(&caller.list, id, &change)
        .await?;
    follow::soon(state);
    Ok(Scim(StatusCode::OK, answer::person(state, &person)))
}

pub(super) async fn delete(
    State(state): State<AppState>,
    caller: Caller,
    Id(id): Id,
) -> Result<StatusCode, ScimError> {
    state.db().delete_scim_person(&caller.list, id).await?;
    follow::soon(&state);
    Ok(StatusCode::NO_CONTENT)
}
