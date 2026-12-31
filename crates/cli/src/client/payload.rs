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
                let file = file.map_err(|error| ClientError::Unreadable {
                    path: path.display().to_string(),
                    why: error.to_string(),
                })?;
                Ok(request
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .header(header::CONTENT_LENGTH, *bytes)
                    .body(file))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It says which file, and nothing of the client or the server.
    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_named() {
        zettel_tls::use_ring();
        let request = reqwest::Client::new().post("http://localhost");
        let file = Payload::File {
            path: "nowhere/family.zip".into(),
            bytes: 1,
        };
        let error = file.put_into(request).await.unwrap_err();
        let said = error.to_string();
        assert!(
            said.starts_with("cannot read nowhere/family.zip: "),
            "{said}"
        );
    }
}
