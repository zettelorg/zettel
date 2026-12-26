//! Requests to the provider: short, small, and never redirected.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode, redirect};
use url::Url;

use crate::Error;
use crate::address::Reach;
use crate::tls::use_ring;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For one whole request, its answer included.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The largest answer that is read.
const MAX_BODY: usize = 256 * 1024;

#[derive(Clone)]
pub(crate) struct Http(reqwest::Client);

pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) body: Vec<u8>,
}

impl Http {
    pub(crate) fn new(reach: Reach) -> Result<Self, Error> {
        use_ring();
        let builder = reqwest::Client::builder()
            .user_agent("zettel")
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            // A redirect could carry the client secret, or this server's trust, somewhere else.
            .redirect(redirect::Policy::none())
            // Another crate of the workspace turns these on. Nothing here needs them.
            .no_gzip()
            .no_brotli();
        let builder = match reach {
            Reach::Network => builder.https_only(true),
            // A proxy would get to read the client secret, which is not encrypted here.
            Reach::ThisMachine => builder.no_proxy(),
        };
        Ok(Self(builder.build()?))
    }

    pub(crate) fn get(&self, url: &Url) -> RequestBuilder {
        self.0.get(url.clone())
    }

    pub(crate) fn post(&self, url: &Url) -> RequestBuilder {
        self.0.post(url.clone())
    }
}

/// Sends a request and reads the answer. Redirects and passing troubles are errors already; a
/// refusal is for the caller to read.
pub(crate) async fn send(request: RequestBuilder) -> Result<Answer, Error> {
    let mut response = request.send().await?;
    let status = response.status();
    check_status(status)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(Error::invalid("an answer is too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { status, body })
}

/// A document that must be there.
pub(crate) async fn fetch(request: RequestBuilder) -> Result<Vec<u8>, Error> {
    let answer = send(request).await?;
    if answer.status != StatusCode::OK {
        return Err(Error::Invalid(format!("it answered {}", answer.status)));
    }
    Ok(answer.body)
}

fn check_status(status: StatusCode) -> Result<(), Error> {
    let passing = [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS];
    if status.is_server_error() || passing.contains(&status) {
        return Err(Error::Unavailable(format!("it answered {status}")));
    }
    if status.is_redirection() {
        return Err(Error::Invalid(format!(
            "it answered {status}, and redirects are not followed"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_says_whether_trying_again_helps() {
        for status in [408, 429, 500, 502, 503] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(matches!(check_status(status), Err(Error::Unavailable(_))));
        }
        for status in [301, 302, 303, 307, 308] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(matches!(check_status(status), Err(Error::Invalid(_))));
        }
        for status in [200, 400, 401] {
            assert!(check_status(StatusCode::from_u16(status).unwrap()).is_ok());
        }
    }
}
