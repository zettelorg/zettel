//! Previews of links: what a server has found behind a link, kept with the page that it is on.
//!
//! Somebody who edits a page asks for one (`ask.rs`). That only writes down that it waits. The server
//! takes one after the other (`work.rs`), fetches it without a transaction or a connection, and stores
//! what it has found, in the name of whoever asked: if they cannot edit the page any more, nothing is fetched or
//! stored for them.
//!
//! A picture is stored like a file and counts for the workspace, but only previews have it.
//!
//! A preview is there for as long as its link is in the text of its page: `life.rs`. Whether it is shown to
//! anybody is the server's to say: `stored.rs`.

mod ask;
mod finish;
pub(crate) mod life;
mod read;
mod stored;
mod usage;
mod work;

pub use ask::{AskedPreview, MOST_ON_A_PAGE};
pub use finish::{FoundPreview, LedTo, PreviewCost, PreviewOutcome};
pub use life::UNLINKED_MINUTES;
pub(crate) use read::PreviewRow;
pub use stored::StoredPreviews;
pub use work::{BusyWith, MOST_TRIES, PreviewJob};
