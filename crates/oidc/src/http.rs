//! Requests to the provider: short, small, and never redirected.

use std::time::Duration;

use reqwest::{RequestBuilder, Response, StatusCode, redirect, retry};
use url::Url;
use zettel_tls::use_ring;

use crate::Error;
use crate::address::Reach;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For one whole request, its answer included.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
/// The largest answer that is read.
const MAX_BODY: usize = 256 * 1024;

pub(crate) struct Http(reqwest::Client);

pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) body: Vec<u8>,
}

impl Http {
    /// Reads the system's certificates from disk, so this must not run on a runtime thread.
    pub(crate) fn new(reach: Reach) -> Result<Self, Error> {
        use_ring();
        let builder = reqwest::Client::builder()
            .user_agent("zettel")
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            // A code is good for one request, and a second one can end what the first began. The library sends
            // some requests again by itself: see the client of `ztl`.
            .retry(retry::never())
            .pool_max_idle_per_host(0)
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

/// Sends a request and reads the answer, whose status `check` accepts.
async fn read(
    request: RequestBuilder,
    check: fn(StatusCode) -> Result<(), Error>,
) -> Result<Answer, Error> {
    answer(request.send().await?, check).await
}

async fn answer(
    mut response: Response,
    check: fn(StatusCode) -> Result<(), Error>,
) -> Result<Answer, Error> {
    let status = response.status();
    check(status)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(Error::invalid("an answer is too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { status, body })
}

/// Why there is no answer to a request.
pub(crate) enum Unsent {
    /// There was no connection for it, so the provider got nothing.
    NotSent(Error),
    /// It may have got all of it.
    Sent(Error),
}

/// As [`send`], for a request that does something at the provider which can be done one time only.
pub(crate) async fn send_once(request: RequestBuilder) -> Result<Answer, Unsent> {
    let response = request.send().await.map_err(|error| {
        let nothing_was_sent = error.is_connect() || error.is_builder();
        let error = Error::from(error);
        if nothing_was_sent {
            Unsent::NotSent(error)
        } else {
            Unsent::Sent(error)
        }
    })?;
    answer(response, check_reply).await.map_err(Unsent::Sent)
}

/// Asks for something that the provider may refuse, which is for the caller to read. Redirects and
/// passing troubles are errors already.
pub(crate) async fn send(request: RequestBuilder) -> Result<Answer, Error> {
    read(request, check_reply).await
}

/// Reads a document that must be there. If it is not, that says nothing about the provider: while
/// it restarts, a proxy in front of it answers 404 or something else of its own.
pub(crate) async fn fetch(request: RequestBuilder) -> Result<Vec<u8>, Error> {
    Ok(read(request, check_document).await?.body)
}

/// Asks for the same without reading it: whether anything answers for the provider.
pub(crate) async fn is_there(request: RequestBuilder) -> Result<(), Error> {
    check_document(request.send().await?.status())
}

fn describe(status: StatusCode) -> String {
    if status.is_redirection() {
        return format!("it answered {status}, and redirects are not followed");
    }
    format!("it answered {status}")
}

fn check_document(status: StatusCode) -> Result<(), Error> {
    if status == StatusCode::OK {
        return Ok(());
    }
    Err(Error::Unavailable(describe(status)))
}

fn check_reply(status: StatusCode) -> Result<(), Error> {
    let passing = [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS];
    if status.is_server_error() || passing.contains(&status) {
        return Err(Error::Unavailable(describe(status)));
    }
    if status.is_redirection() {
        return Err(Error::Invalid(describe(status)));
    }
    Ok(())
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod connections;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_says_whether_trying_again_helps() {
        for status in [408, 429, 500, 502, 503] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(matches!(check_reply(status), Err(Error::Unavailable(_))));
        }
        for status in [301, 302, 303, 307, 308] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(matches!(check_reply(status), Err(Error::Invalid(_))));
        }
        for status in [200, 400, 401] {
            assert!(check_reply(StatusCode::from_u16(status).unwrap()).is_ok());
        }
        assert!(check_document(StatusCode::OK).is_ok());
        for status in [201, 204, 302, 400, 403, 404, 500] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(matches!(check_document(status), Err(Error::Unavailable(_))));
        }
    }
}
