//! What somebody is told who is not let in: into a workspace, to a change, or to the server at all.
//!
//! A refusal that belongs to one area is beside the code of that area.

use zettel_api::ApiErrorCode;

use crate::Refusal;

impl Refusal {
    /// For a workspace that does not exist and for one the caller is not in: the two must not be
    /// told apart.
    pub const NO_WORKSPACE: Self = Self::new(ApiErrorCode::NotFound, "no such workspace");

    /// For a member whose role does not allow something.
    pub const ROLE_TOO_LOW: Self = Self::new(
        ApiErrorCode::Forbidden,
        "your role in this workspace does not allow this",
    );

    /// For an API token whose scope does not allow something its owner may do.
    pub const TOKEN_TOO_WEAK: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this API token does not allow this",
    );

    /// For a program that may only go into one space, and asks for something else.
    pub const CONFINED: Self =
        Self::new(ApiErrorCode::Forbidden, "this API token is for one space");

    /// For the assistant of the server, whatever it asks for that is not reading pages.
    pub const ASSISTANT_ONLY_READS: Self = Self::new(
        ApiErrorCode::Forbidden,
        "the assistant reads pages and does nothing else",
    );

    /// For someone who would join a workspace twice.
    pub const ALREADY_A_MEMBER: Self =
        Self::new(ApiErrorCode::Conflict, "already a member of this workspace");

    /// For somebody who is signed in, and is no admin of this server.
    pub const NOT_AN_ADMIN: Self = Self::new(
        ApiErrorCode::Forbidden,
        "only an admin of this server may do this",
    );

    /// For the right password of an account that has to sign in through the provider. A wrong one stays
    /// `invalid_credentials`, so this tells nobody anything about somebody else's account.
    pub const PASSWORD_SIGN_IN_OFF: Self = Self::new(
        ApiErrorCode::PasswordSignInOff,
        "this account signs in through the provider, not with a password",
    );

    /// For a change to the ways into an account, by a session that is older than 15 minutes.
    pub const REAUTHENTICATE: Self =
        Self::new(ApiErrorCode::Reauthenticate, "sign in again to do this");

    /// For a yes to a question that nobody asked, or too long ago.
    pub const NOTHING_TO_CONFIRM: Self = Self::new(
        ApiErrorCode::NotFound,
        "there is nothing to confirm, or it took too long",
    );

    /// For an account, or somebody at the provider, that is connected already.
    pub const CONNECTED_ALREADY: Self = Self::new(
        ApiErrorCode::Conflict,
        "one of the two is connected already",
    );

    /// For a setup, invite or reset link that cannot be used. One answer for all of them, so that it
    /// does not tell whether there ever was such a link.
    pub const LINK_INVALID: Self =
        Self::new(ApiErrorCode::LinkInvalid, "this link is not valid any more");

    /// For someone who shows no valid credential.
    pub const SIGN_IN_FIRST: Self = Self::new(ApiErrorCode::Unauthenticated, "sign in first");
}
