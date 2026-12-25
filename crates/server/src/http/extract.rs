//! Request data, with the API's own error when it is not acceptable.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Request};
use serde::de::DeserializeOwned;

use crate::app_error::AppError;

/// The JSON body. A handler that takes one lists it last: the caller must be known to be allowed
/// before anything they sent is looked at.
#[derive(Debug)]
pub(crate) struct Body<T>(pub(crate) T);

impl<S, T> FromRequest<S> for Body<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(request: Request, state: &S) -> Result<Self, AppError> {
        let body: Result<Json<T>, JsonRejection> = Json::from_request(request, state).await;
        let Json(body) = body?;
        Ok(Self(body))
    }
}
