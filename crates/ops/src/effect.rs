//! What a route declares about itself in `x-…`, and what follows for the MCP server.

use std::fmt;

use crate::operation::{Answer, Body};

/// An enum whose variants are words in the document.
macro_rules! words {
    ($(#[$about:meta])* $visibility:vis $name:ident { $($(#[$note:meta])* $variant:ident = $word:literal,)+ }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        $visibility enum $name {
            $($(#[$note])* $variant,)+
        }

        impl $name {
            pub(crate) fn read(word: &str) -> Option<Self> {
                match word {
                    $($word => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self {
                    $(Self::$variant => $word,)+
                })
            }
        }
    };
}
pub(crate) use words;

words! {
    /// `x-audience`: who may call a route. Routes for the server of a sign-in provider are in no
    /// [`Catalog`](crate::Catalog).
    pub Audience {
        Public = "public",
        Session = "session",
        InstanceAdmin = "instance_admin",
        /// Whom the admins of the server have let in as more than a guest, or only those admins, as it is set.
        WorkspaceMaker = "workspace_maker",
        /// Guests too.
        Member = "member",
        FullMember = "full_member",
        WorkspaceAdmin = "workspace_admin",
        WorkspaceOwner = "workspace_owner",
        /// An API token, and never a session.
        Token = "token",
    }
}

words! {
    /// `x-effect`: what a route does to things. One that can do several has the last of them in this
    /// order.
    pub Effect {
        /// Nothing changes. Every GET, and a POST that only asks.
        Read = "read",
        /// Something new, and nothing that exists changes.
        Add = "add",
        /// Something that exists changes. No promise that it can be put back.
        Change = "change",
        /// Somebody can see or do more or less than before.
        Share = "share",
        /// Gone for good.
        Destroy = "destroy",
    }
}

words! {
    /// `x-level`: what the caller must be able to do with the page or space.
    pub Level {
        View = "view",
        Comment = "comment",
        Edit = "edit",
        Full = "full",
    }
}

/// `x-token`: the least scope an API token needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenNeed {
    /// Anybody may call it, with or without one.
    NotAsked,
    /// `none`: no token gets in, whatever its scope.
    Refused,
    Read,
    Write,
    Full,
    Admin,
}

impl TokenNeed {
    pub(crate) fn read(word: &str) -> Option<Self> {
        match word {
            "none" => Some(Self::Refused),
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "full" => Some(Self::Full),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }
}

/// How an AI client reaches a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exposure {
    /// In the short list that a client gets first: `x-mcp: "core"`.
    Core,
    Listed,
    /// Whatever shares, deletes for good, or takes a token that may do more than write. A client that has it
    /// in its list calls it by its own name, and no tool that runs others runs it there. `zettel-mcp` keeps a
    /// few of those that only take such a token out of its short list, where they are found and run.
    ByName,
    Off(Reason),
}

/// Why a route is no tool. Every reason follows from the route itself, so nobody can leave one out by
/// hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Its handler is not written (`x-not-built`): nobody is offered what answers `internal`.
    NotBuilt,
    RefusesTokens,
    NeedsNoToken,
    Socket,
    Redirect,
    /// It answers with a file.
    Bytes,
    /// Its answer goes on for as long as somebody listens. A tool answers once.
    Events,
}

impl Exposure {
    pub(crate) fn of(
        token: TokenNeed,
        effect: Effect,
        (body, answer): (&Body, &Answer),
        is_core: bool,
        is_built: bool,
    ) -> Self {
        let off = match (token, body, answer) {
            (TokenNeed::NotAsked, _, _) => Some(Reason::NeedsNoToken),
            (TokenNeed::Refused, _, _) => Some(Reason::RefusesTokens),
            (_, _, Answer::Socket) => Some(Reason::Socket),
            (_, _, Answer::Redirect) => Some(Reason::Redirect),
            (_, _, Answer::Bytes(_)) => Some(Reason::Bytes),
            (_, _, Answer::Events(_)) => Some(Reason::Events),
            // A file that is sent can be written as text, as long as it is small.
            (_, Body::None | Body::Json(_) | Body::Bytes, Answer::Nothing | Answer::Json(_)) => {
                None
            }
        };
        // Before every other reason: whatever else it is, it does nothing yet.
        let off = if is_built {
            off
        } else {
            Some(Reason::NotBuilt)
        };
        let is_for_few = matches!(token, TokenNeed::Full | TokenNeed::Admin);
        match (off, effect) {
            (Some(reason), _) => Self::Off(reason),
            (None, Effect::Share | Effect::Destroy) => Self::ByName,
            (None, Effect::Add | Effect::Change) if is_for_few => Self::ByName,
            (None, Effect::Read | Effect::Add | Effect::Change) if is_core => Self::Core,
            (None, Effect::Read | Effect::Add | Effect::Change) => Self::Listed,
        }
    }
}
