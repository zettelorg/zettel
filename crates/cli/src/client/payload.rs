//! What goes along with a request.

use std::path::PathBuf;

use reqwest::{RequestBuilder, header};
use tokio::fs::File;

use super::ClientError;

#[derive(Debug)]
pub(crate) enum Payload {
    Nothing,
    Json(String),
    /// The bytes of a file on this machine. Each try reads it from its beginning.
    File {
        path: PathBuf,
        bytes: u64,
    },
}

impl From<Option<String>> for Payload {
    fn from(json: Option<String>) -> Self {
        json.map_or(Self::Nothing, Self::Json)
    }
}

impl Payload {
    pub(super) async fn put_into(
        &self,
        request: RequestBuilder,
    ) -> Result<RequestBuilder, ClientError> {
        match self {
            Self::Nothing => Ok(request),
            Self::Json(json) => Ok(request
                .header(header::CONTENT_TYPE, "application/json")
                .body(json.clone())),
            Self::File { path, bytes } => {
                let file = File::open(path).await;
                let file = file.map_err(|error| {
                    ClientError::NoClient(format!("{} is not there: {error}", path.display()))
                })?;
                Ok(request
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .header(header::CONTENT_LENGTH, *bytes)
                    .body(file))
            }
        }
    }
}
