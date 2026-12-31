//! Names in a request that its route does not have are refused, for every route alike. Which names there are is in the
//! document alone (`zettel_ops::UnknownName`), so what it says and what the server does cannot differ, and no type of
//! `crates/api` says anything about it.

use axum::extract::{MatchedPath, Request};
use axum::http::{Extensions, Method};
use axum::middleware::Next;
use axum::response::Response;
use serde::de::DeserializeOwned;
use url::form_urlencoded;
use zettel_ops::{Body, SchemaRef, UnknownName};

use super::extract::parse;
use crate::app_error::{AppError, BODY};
use crate::meta::takes_any_query;
use crate::openapi::{catalog, operation};

impl From<UnknownName> for AppError {
    fn from(unknown: UnknownName) -> Self {
        Self::bad_request(unknown.field(), unknown.to_string())
    }
}

/// What the body of a request is by the document. `None` for a route that is not in it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Documented(Option<&'static SchemaRef>);

impl Documented {
    /// # Errors
    ///
    /// As for [`catalog`].
    pub(crate) fn of(method: &Method, extensions: &Extensions) -> Result<Self, AppError> {
        Self::at(method, route(extensions))
    }

    /// The same for the path of a route as axum has it.
    pub(crate) fn at(method: &Method, route: &str) -> Result<Self, AppError> {
        let operation = operation(method, route)?;
        Ok(Self(operation.and_then(
            |operation| match &operation.body {
                Body::Json(schema) => Some(schema),
                Body::None | Body::Bytes => None,
            },
        )))
    }

    /// Reads a body, if every name in it is one of those.
    ///
    /// # Errors
    ///
    /// `bad_request` about the first thing that is wrong, and as for [`catalog`].
    pub(crate) fn read<T: DeserializeOwned>(self, bytes: &[u8]) -> Result<T, AppError> {
        if let Some(schema) = self.0 {
            // It would be read as an object whose fields come in the order in which they are declared, and an empty one as
            // an object that leaves out all of them. Nobody is told that order, and no name says what is meant.
            if bytes.trim_ascii_start().starts_with(b"[") {
                let message = "this is a list: send an object, in which each field has its name";
                return Err(AppError::bad_request(BODY, message));
            }
            let catalog =
                catalog().map_err(|problems| AppError::Internal(problems.clone().into()))?;
            let mut json = serde_json::Deserializer::from_slice(bytes);
            if let Some(unknown) = catalog.schemas().unknown_name(schema, &mut json) {
                return Err(unknown.into());
            }
        }
        parse(bytes)
    }
}

/// Refuses a query with a name that the route does not have, also of a route that has none at all, but for the few that
/// [`takes_any_query`] names.
///
/// It comes before anybody is asked who they are. Nobody learns anything by it: the names are in the document, which
/// everybody can read.
pub(super) async fn known_query(request: Request, next: Next) -> Result<Response, AppError> {
    let route = route(request.extensions());
    if let Some(query) = request.uri().query()
        && !takes_any_query(route)
        && let Some(operation) = operation(request.method(), route)?
    {
        let names: Vec<_> = form_urlencoded::parse(query.as_bytes())
            .map(|(name, _)| name)
            .collect();
        if let Some(unknown) = operation.unknown_in_query(names.iter().map(AsRef::as_ref)) {
            return Err(unknown.into());
        }
    }
    Ok(next.run(request).await)
}

fn route(extensions: &Extensions) -> &str {
    let route = extensions.get::<MatchedPath>();
    route.map_or("", MatchedPath::as_str)
}
