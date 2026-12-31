//! An answer as it comes in: whole for most, and piece by piece for a file that may be larger than memory.

use reqwest::header::{self, HeaderMap};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use zettel_ops::Media;

use super::{
    Client, ClientError, Errand, MAX_ANSWER, MAX_REFUSAL, Repeat, Reply, Waits, patiently,
};

/// An answer whose body has not been read yet.
pub(crate) struct Incoming {
    response: Response,
    address: String,
}

impl Incoming {
    /// Sends a request once, and waits for the answer to begin.
    pub(super) async fn of(request: RequestBuilder, address: &str) -> Result<Self, ClientError> {
        let sent = request.send().await;
        Ok(Self {
            response: sent.map_err(|error| ClientError::lost(error, address))?,
            address: address.to_owned(),
        })
    }

    fn status(&self) -> StatusCode {
        self.response.status()
    }

    fn headers(&self) -> &HeaderMap {
        self.response.headers()
    }

    /// Whether it is the file that was asked for. Anything else that comes with success is from a proxy or
    /// from another site.
    fn is_a(&self, kind: Media) -> bool {
        let sent = self.headers().get(header::CONTENT_TYPE);
        self.status().is_success() && sent.is_some_and(|sent| sent == kind.to_string().as_str())
    }

    /// The next piece of the body, and `None` after the last one. A body that ends before the server has said
    /// that it is whole is a failure.
    pub(crate) async fn piece(&mut self) -> Result<Option<impl AsRef<[u8]> + use<>>, ClientError> {
        let piece = self.response.chunk().await;
        piece.map_err(|error| ClientError::lost(error, &self.address))
    }

    /// Reads all of it into memory, whatever its status is.
    pub(super) async fn whole(mut self) -> Result<Reply, ClientError> {
        let status = self.status();
        let headers = std::mem::take(self.response.headers_mut());
        let limit = if status.is_success() {
            MAX_ANSWER
        } else {
            MAX_REFUSAL
        };
        let mut body = Vec::new();
        loop {
            let piece = self.response.chunk().await;
            let piece = piece.map_err(|error| ClientError::lost(error, &self.address))?;
            let Some(piece) = piece else {
                break;
            };
            if body.len() + piece.len() > limit {
                let address = self.address;
                return Err(ClientError::TooLarge { address, limit });
            }
            body.extend_from_slice(&piece);
        }
        Ok(Reply {
            status,
            headers,
            body,
        })
    }
}

impl Client<'_> {
    /// Asks for a file of `kind` that may be larger than memory, and answers when it begins. It only reads, so
    /// it is asked for again as any other request that does.
    pub(crate) async fn download(&self, url: &Url, kind: Media) -> Result<Incoming, ClientError> {
        let address = self.address_of_server();
        let once = || async {
            let request = self.request(Method::GET, url.clone());
            let request = request.header(header::ACCEPT, kind.to_string());
            let incoming = Incoming::of(request, &address).await?;
            if incoming.is_a(kind) {
                return Ok(Ok(incoming));
            }
            Ok(Err(incoming.whole().await?))
        };
        let errand = Errand {
            repeat: Repeat::Reads,
            waits: Waits::Person,
            address: &address,
        };
        match self.answer(patiently(errand, once).await) {
            Ok(incoming) => Ok(incoming),
            Err(error) => Err(self.with_version(error).await),
        }
    }
}
