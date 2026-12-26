//! Why a socket is closed.

/// Every reason to close the socket of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloseReason {
    /// The server is stopping.
    Stopping,
    /// Another server took over, or the room closed after an error of its own.
    Restarting,
    /// The client is too slow, a budget is used up, or the server has no memory left. That is not about how much
    /// this account has open, and soon goes by.
    Busy,
    /// The account has so much open that there is no memory for more. It helps to close something.
    TooMuchOpen,
    /// A frame or an update that is not valid.
    Invalid,
    SignedOut,
    Forbidden,
    /// The page was deleted for good.
    Gone,
    /// The client id belongs to somebody else, or to a newer socket.
    ClientIdTaken,
    /// The body cannot be read.
    Unreadable,
    /// The page has a new document.
    StartedOver,
    /// The update or the document is too large.
    TooLarge,
    /// The page takes more memory than this server has for one page, even if nobody has anything else open. It is as
    /// it was, and a larger server can open it.
    TooLargeHere,
    /// The client has another version of the document schema.
    OtherSchema,
}

/// What the browser does next. If it has edits that are not stored, it shows them for copying
/// before it gives up the document, whatever the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AfterClose {
    /// It joins again by itself, with the document and the edits it has.
    Reconnect,
    /// It joins again by itself, with a new document.
    StartFresh,
    /// It waits for the person.
    Stop,
}

impl CloseReason {
    pub const ALL: [Self; 14] = [
        Self::Stopping,
        Self::Restarting,
        Self::Busy,
        Self::TooMuchOpen,
        Self::Invalid,
        Self::SignedOut,
        Self::Forbidden,
        Self::Gone,
        Self::ClientIdTaken,
        Self::Unreadable,
        Self::StartedOver,
        Self::TooLarge,
        Self::TooLargeHere,
        Self::OtherSchema,
    ];

    /// The code in the WebSocket's close frame.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Stopping => 1001,
            Self::Restarting => 1012,
            Self::Busy => 1013,
            Self::TooMuchOpen => 4429,
            Self::Invalid => 4400,
            Self::SignedOut => 4401,
            Self::Forbidden => 4403,
            Self::Gone => 4404,
            Self::ClientIdTaken => 4409,
            Self::Unreadable => 4410,
            Self::StartedOver => 4412,
            Self::TooLarge => 4413,
            Self::TooLargeHere => 4507,
            Self::OtherSchema => 4426,
        }
    }

    #[must_use]
    pub const fn after(self) -> AfterClose {
        match self {
            Self::Stopping | Self::Restarting | Self::Busy | Self::TooMuchOpen => {
                AfterClose::Reconnect
            }
            Self::ClientIdTaken | Self::StartedOver => AfterClose::StartFresh,
            Self::Invalid
            | Self::SignedOut
            | Self::Forbidden
            | Self::Gone
            | Self::Unreadable
            | Self::TooLarge
            | Self::TooLargeHere
            | Self::OtherSchema => AfterClose::Stop,
        }
    }
}
