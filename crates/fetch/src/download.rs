//! A file that is on its way. Nothing of it is kept here, so it can have any size.

use bytes::Bytes;
use hyper::header;
use tracing::instrument::WithSubscriber as _;
use tracing::subscriber::NoSubscriber;
use url::Url;

use crate::Failure;
use crate::exchange::{Coming, Take, text};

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

/// A file whose answer has begun. The connection ends when this is dropped, however much has come.
pub struct Download {
    address: Url,
    coming: Coming,
}

impl std::fmt::Debug for Download {
    /// Without the address, which is for no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Download");
        shown.field("size", &self.size()).finish_non_exhaustive()
    }
}

impl Download {
    pub(crate) fn new(address: Url, coming: Coming) -> Self {
        Self { address, coming }
    }

    /// The address that answered, which is another one than the first if that has sent the server on.
    #[must_use]
    pub fn address(&self) -> &Url {
        &self.address
    }

    /// How many bytes there will be, if the other server says so. Then exactly as many come, or [`Download::next`] fails.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.coming.size()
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
