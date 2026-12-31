//! Fetches what is behind an address that somebody else has chosen: for the preview of a link, or a file that goes on a page.
//!
//! Whoever chooses the address must not reach what only this server can reach, nor find out about it. So:
//!
//! - **What is looked at is what is connected to.** A name is looked up once for each connection, every address that
//!   comes back has to be allowed, and one of those is dialled. There is no second lookup that could say something
//!   else. A redirect is a new address, and is looked at like the first. The types hold that: a [`Network`] connects
//!   only to a [`Reachable`], which only the rules of `zettel-reach` make, and which has no name in it.
//! - Only public addresses, unless the admin of the server has listed others: see [`Allowed`].
//! - Everything has a limit: time, size, redirects. Nothing is unpacked. Only a [`Download`] has no limit but that its answer
//!   begins in time: it is not kept here, and whoever takes it counts its bytes.
//! - A step that comes to nothing takes the same time whatever the reason, so that time does not tell a name of the
//!   server's network from one that nobody has.
//! - Nothing goes along: no cookie, no referrer, no proxy of the environment.
//! - No address is logged, at any level: the libraries below have nobody to tell it.
//!
//! What comes back are strings of a stranger. This crate finds them in the page, and never makes markup of them.

mod download;
mod exchange;
mod fetcher;
mod head;
mod network;
mod page;
mod tls;

pub use download::{Download, Length};
pub use fetcher::{Fetcher, Meter, PictureBytes, STEP_TIME};
pub use network::{Connection, Line, Network};
pub use page::{Described, Page};
// Where it goes is for `zettel-reach` to say. These are its words, for whoever makes a `Fetcher` or a `Network`.
use zettel_reach::Refusal;
pub use zettel_reach::{
    Allowed, BadEntry, BadRange, Own, Range, Reachable, Rules, Schemes, ranges,
};

/// Why nothing came of it. Whoever asked for a preview is not told: the differences say how the network of the server
/// answers. Whoever asked for a file is, because without the reason they cannot choose another address, but not whether a name
/// is unknown or leads to where this server does not go: `NotAllowed` and `NoSuchName` have the same words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// It leads, or was sent on, to where this server does not go.
    #[error("the address is not allowed")]
    NotAllowed,
    /// Not `http` or `https`, `http` where only `https` is allowed, or an unusual port.
    #[error("the scheme or the port is not allowed")]
    Unsuitable,
    /// No address was found for this name. Nobody has it, or whoever knows did not answer: the system does not say which.
    #[error("there is no address for the name")]
    NoSuchName,
    /// Nobody answers, or not with HTTP.
    #[error("nothing answered")]
    NotReached,
    /// The certificate is for another name, or nobody vouches for it.
    #[error("the certificate cannot be trusted")]
    NotTrusted,
    /// There is a server, and it says something else than that it has this.
    #[error("the answer was {0}")]
    Answered(u16),
    #[error("it took too long")]
    TooSlow,
    #[error("it is too large")]
    TooLarge,
    #[error("it was sent on too often")]
    TooManyRedirects,
    #[error("the answer was no page or no picture")]
    NotThere,
    /// A file without encryption that ends when the connection does. If its server breaks off, that looks the same.
    #[error("the answer does not say where it ends")]
    EndUnknown,
    /// Nothing about the link: nothing was fetched, because nobody could tell whether the address is the server's
    /// own.
    #[error("this machine could not say which address it would connect from")]
    OwnAddressUnknown,
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotAllowed => Self::NotAllowed,
            Refusal::Unsuitable => Self::Unsuitable,
            Refusal::Unknown => Self::OwnAddressUnknown,
        }
    }
}
