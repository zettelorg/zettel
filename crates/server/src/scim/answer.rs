//! What the provider gets for an answer: resources, lists, what this server can do, and errors, each in the form that the
//! standard has for it.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use zettel_db::DbError;
use zettel_db::sso::{ScimGroup, ScimPage, ScimPerson};

use super::patch::MOST;
use super::resource::Unusable;
use super::{BASE, BODY_LIMIT, Caller, PAGE};
use crate::app_error::AppError;
use crate::{ApiError, AppState};

const USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
const GROUP: &str = "urn:ietf:params:scim:schemas:core:2.0:Group";
const LIST: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
const ERROR: &str = "urn:ietf:params:scim:api:messages:2.0:Error";
const CONFIG: &str = "urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig";
const TYPE: &str = "urn:ietf:params:scim:schemas:core:2.0:ResourceType";
const SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:Schema";

/// JSON with the name that the standard has for it.
#[derive(Debug)]
pub(super) struct Scim(pub(super) StatusCode, pub(super) Value);

impl IntoResponse for Scim {
    fn into_response(self) -> Response {
        let kind = HeaderValue::from_static("application/scim+json");
        (self.0, [(header::CONTENT_TYPE, kind)], Json(self.1)).into_response()
    }
}

/// Why something was not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ScimError {
    status: StatusCode,
    /// `scimType`.
    kind: Option<&'static str>,
    detail: String,
    /// In seconds.
    wait: Option<u64>,
}

impl ScimError {
    pub(super) fn not_found() -> Self {
        Self::plain(
            StatusCode::NOT_FOUND,
            "there is nobody and nothing with this id on the list",
        )
    }

    pub(super) fn unknown_caller() -> Self {
        Self::plain(
            StatusCode::UNAUTHORIZED,
            "this needs the secret that an admin of this server has made for the sign-in provider",
        )
    }

    fn plain(status: StatusCode, detail: &str) -> Self {
        Self {
            status,
            kind: None,
            detail: detail.to_owned(),
            wait: None,
        }
    }
}

impl From<Unusable> for ScimError {
    fn from(Unusable { kind, detail }: Unusable) -> Self {
        Self {
            kind: Some(kind),
            ..Self::plain(StatusCode::BAD_REQUEST, detail)
        }
    }
}

impl From<AppError> for ScimError {
    /// With the log line, the status and the words that any other route has for it.
    fn from(error: AppError) -> Self {
        let error = ApiError::from(error);
        let kind = match error.status() {
            StatusCode::BAD_REQUEST => Some("invalidSyntax"),
            StatusCode::CONFLICT => Some("mutability"),
            _ => None,
        };
        Self {
            kind,
            wait: error.retry_after(),
            ..Self::plain(error.status(), error.message())
        }
    }
}

impl From<DbError> for ScimError {
    fn from(error: DbError) -> Self {
        AppError::from(error).into()
    }
}

impl IntoResponse for ScimError {
    fn into_response(self) -> Response {
        let mut body = json!({
            "schemas": [ERROR], "status": self.status.as_str(), "detail": self.detail,
        });
        if let Some(kind) = self.kind {
            body["scimType"] = json!(kind);
        }
        let mut response = Scim(self.status, body).into_response();
        let headers = response.headers_mut();
        if self.status == StatusCode::UNAUTHORIZED {
            let how = HeaderValue::from_static("Bearer realm=\"zettel\"");
            headers.insert(header::WWW_AUTHENTICATE, how);
        }
        if let Some(wait) = self.wait {
            headers.insert(header::RETRY_AFTER, wait.into());
        }
        response
    }
}

/// Where a resource is, for whoever reads this list.
pub(super) fn address(state: &AppState, kind: &str, id: impl std::fmt::Display) -> String {
    let own = state.config().public_url.origin();
    format!("{own}{BASE}/{kind}/{id}")
}

/// What the provider has written about somebody, and nothing that this server knows of them besides.
pub(super) fn person(state: &AppState, person: &ScimPerson) -> Value {
    let name = person.name.as_ref().map(|name| name.as_str());
    let mut body = json!({
        "schemas": [USER], "id": person.id, "externalId": person.subject, "userName": person.user_name,
        "active": person.is_active,
        "meta": { "resourceType": "User", "location": address(state, "Users", person.id) },
    });
    if let Some(name) = name {
        body["displayName"] = json!(name);
        body["name"] = json!({ "formatted": name });
    }
    if let Some(email) = &person.email {
        body["emails"] = json!([{ "value": email.as_str(), "primary": true }]);
    }
    body
}

pub(super) fn group(state: &AppState, group: &ScimGroup) -> Value {
    let members = group
        .members
        .iter()
        .map(|id| json!({ "value": id, "type": "User" }));
    let mut body = json!({
        "schemas": [GROUP], "id": group.id, "displayName": group.name, "members": members.collect::<Vec<_>>(),
        "meta": { "resourceType": "Group", "location": address(state, "Groups", group.id) },
    });
    if let Some(id) = &group.external_id {
        body["externalId"] = json!(id);
    }
    body
}

/// A piece of a list that begins after `before` others.
pub(super) fn list<T>(page: &ScimPage<T>, before: u32, show: impl Fn(&T) -> Value) -> Scim {
    let resources: Vec<Value> = page.items.iter().map(show).collect();
    let body = json!({
        "schemas": [LIST], "totalResults": page.total, "startIndex": u64::from(before) + 1,
        "itemsPerPage": resources.len(), "Resources": resources,
    });
    Scim(StatusCode::OK, body)
}

/// What this server can do. authentik sends the changes of a group in pieces of `bulk.maxOperations`, also where nothing
/// can be sent in bulk.
pub(super) async fn config(State(state): State<AppState>, _: Caller) -> Scim {
    let no = json!({ "supported": false });
    let body = json!({
        "schemas": [CONFIG],
        "patch": { "supported": true },
        "bulk": { "supported": false, "maxOperations": MOST, "maxPayloadSize": BODY_LIMIT },
        "filter": { "supported": true, "maxResults": PAGE },
        "changePassword": no, "sort": no, "etag": no,
        "authenticationSchemes": [{
            "type": "oauthbearertoken", "name": "Bearer",
            "description": "The secret that an admin of this server has made under Single sign-on",
        }],
        "meta": { "resourceType": "ServiceProviderConfig",
                  "location": format!("{}{BASE}/ServiceProviderConfig", state.config().public_url.origin()) },
    });
    Scim(StatusCode::OK, body)
}

/// The two kinds of resources, all of them at once.
pub(super) async fn resource_types(State(state): State<AppState>, _: Caller) -> Scim {
    let kinds = [("User", "Users", USER), ("Group", "Groups", GROUP)];
    let kinds = kinds.map(|(name, path, schema)| {
        json!({
            "schemas": [TYPE], "id": name, "name": name, "endpoint": format!("/{path}"), "schema": schema,
            "meta": { "resourceType": "ResourceType", "location": address(&state, "ResourceTypes", name) },
        })
    });
    whole(kinds.to_vec())
}

fn whole(items: Vec<Value>) -> Scim {
    let page = ScimPage {
        total: u64::try_from(items.len()).unwrap_or_default(),
        items,
    };
    list(&page, 0, Value::clone)
}

/// The attributes that are kept. Everything else that is sent is read over.
pub(super) async fn schemas(State(state): State<AppState>, _: Caller) -> Scim {
    let one = |name: &str, kind: &str, is_required: bool| {
        json!({
            "name": name, "type": kind, "multiValued": false, "required": is_required, "caseExact": name != "userName",
            "mutability": "readWrite", "returned": "default", "uniqueness": "none",
        })
    };
    let several = |name: &str, parts: Vec<Value>| {
        json!({
            "name": name, "type": "complex", "multiValued": true, "required": false, "mutability": "readWrite",
            "returned": "default", "subAttributes": parts,
        })
    };
    let user = vec![
        one("externalId", "string", true),
        one("userName", "string", true),
        one("displayName", "string", false),
        json!({
            "name": "name", "type": "complex", "multiValued": false, "required": false, "mutability": "readWrite",
            "returned": "default", "subAttributes": [
                one("formatted", "string", false),
                one("givenName", "string", false),
                one("familyName", "string", false),
            ],
        }),
        one("active", "boolean", false),
        several(
            "emails",
            vec![
                one("value", "string", false),
                one("primary", "boolean", false),
            ],
        ),
    ];
    let group = vec![
        one("externalId", "string", false),
        one("displayName", "string", true),
        several("members", vec![one("value", "string", false)]),
    ];
    let schema = |id: &str, name: &str, attributes: Vec<Value>| {
        json!({
            "schemas": [SCHEMA], "id": id, "name": name, "attributes": attributes,
            "meta": { "resourceType": "Schema", "location": address(&state, "Schemas", id) },
        })
    };
    whole(vec![
        schema(USER, "User", user),
        schema(GROUP, "Group", group),
    ])
}
