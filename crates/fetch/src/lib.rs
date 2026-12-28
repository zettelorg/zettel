//! Fetches what is behind an address that somebody else has chosen, for the preview of a link.
//!
//! Whoever chooses the address must not reach what only this server can reach, nor find out about it. So:
//!
//! - **What is looked at is what is connected to.** A name is looked up once for each connection, every address that
//!   comes back has to be allowed, and one of those is dialled. There is no second lookup that could say something
//!   else. A redirect is a new address, and is looked at like the first. The types hold that: a [`Network`] connects
//!   only to a [`Reachable`], which only the rules of `zettel-reach` make, and which has no name in it.
//! - Only public addresses, unless the admin of the server has listed others: see [`Allowed`].
//! - Everything has a limit: time, size, redirects. Nothing is unpacked.
//! - A step that comes to nothing takes the same time whatever the reason, so that time does not tell a name of the
//!   server's network from one that nobody has.
//! - Nothing goes along: no cookie, no referrer, no proxy of the environment.
//! - No address is logged, at any level: the libraries below have nobody to tell it.
//!
//! What comes back are strings of a stranger. This crate finds them in the page, and never makes markup of them.

mod exchange;
mod fetcher;
mod head;
mod network;
mod page;
mod tls;

pub use fetcher::{Fetcher, Meter, PictureBytes, STEP_TIME};
pub use network::{Connection, Line, Network};
pub use page::{Described, Page};
// Where it goes is for `zettel-reach` to say. These are its words, for whoever makes a `Fetcher` or a `Network`.
use zettel_reach::Refusal;
pub use zettel_reach::{
    Allowed, BadEntry, BadRange, Own, Range, Reachable, Rules, Schemes, ranges,
};

/// Why nothing came of it. For the log and for counting. Whoever asked is not told: the differences say how the
/// network of the server answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// It leads, or was sent on, to where this server does not go.
    #[error("the address is not allowed")]
    NotAllowed,
    /// Not `http` or `https`, `http` where only `https` is allowed, or an unusual port.
    #[error("the scheme or the port is not allowed")]
    Unsuitable,
    /// No such name, nobody answers, a certificate that nobody vouches for, or no HTTP.
    #[error("nothing answered")]
    NotReached,
    #[error("it took too long")]
    TooSlow,
    #[error("it is too large")]
    TooLarge,
    #[error("it was sent on too often")]
    TooManyRedirects,
    #[error("the answer was no page or no picture")]
    NotThere,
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
