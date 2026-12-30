//! A file that is on its way. Nothing of it is kept here, so it can have any size.

use bytes::Bytes;
use hyper::header;
use tracing::instrument::WithSubscriber as _;
use tracing::subscriber::NoSubscriber;
use url::Url;
use zettel_reach::{Scheme, Target};

use crate::Failure;
use crate::exchange::{Coming, End, Take, text};

/// The answer as it comes, whatever it is.
pub(crate) struct AnyFile;

impl Take for AnyFile {
    type Taken = Coming;

    fn accept(&self) -> &'static str {
        "*/*"
    }

    async fn take(&self, coming: Coming) -> Result<Coming, Failure> {
        Ok(coming)
    }
}

/// How much of a file there will be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    /// So many bytes, no more and no fewer.
    Said(u64),
    /// The other server does not say it, and does say when all of it is there.
    Unsaid,
}

/// A file whose answer has begun. The connection ends when this is dropped, however much has come.
///
/// There is only one of an answer whose end can be told from a server that broke off: whoever gets `None` from
/// [`Download::next`] has all of the file.
pub struct Download {
    address: Url,
    length: Length,
    coming: Coming,
}

impl std::fmt::Debug for Download {
    /// Without the address, which is for no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Download");
        shown.field("length", &self.length).finish_non_exhaustive()
    }
}

impl Download {
    /// # Errors
    ///
    /// [`Failure::EndUnknown`] if half of the file would look like all of it.
    pub(crate) fn new(address: Url, coming: Coming) -> Result<Self, Failure> {
        let length = match (coming.end(), Target::read(&address)?.scheme()) {
            (End::After(bytes), Scheme::Http | Scheme::Https) => Length::Said(bytes),
            // An encrypted connection says that it ends, and is broken without that.
            (End::Marked, Scheme::Http | Scheme::Https) | (End::OfConnection, Scheme::Https) => {
                Length::Unsaid
            }
            (End::OfConnection, Scheme::Http) => return Err(Failure::EndUnknown),
        };
        Ok(Self {
            address,
            length,
            coming,
        })
    }

    /// The address that answered, which is another one than the first if that has sent the server on.
    #[must_use]
    pub fn address(&self) -> &Url {
        &self.address
    }

    #[must_use]
    pub fn length(&self) -> Length {
        self.length
    }

    /// The `Content-Type` of the answer, in the words of the other server. It is often wrong.
    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        text(&self.coming.headers, &header::CONTENT_TYPE)
    }

    /// The `Content-Disposition` of the answer, in the words of the other server.
    #[must_use]
    pub fn disposition(&self) -> Option<&str> {
        text(&self.coming.headers, &header::CONTENT_DISPOSITION)
    }

    /// The next bytes, as they came, or `None` at the end. It waits for as long as the other server takes.
    ///
    /// # Errors
    ///
    /// [`Failure::NotReached`] if the answer breaks off.
    pub async fn next(&mut self) -> Result<Option<Bytes>, Failure> {
        // The library would write the address into the log.
        let next = self.coming.next();
        next.with_subscriber(NoSubscriber::default()).await
    }
}
