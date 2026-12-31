//! What somebody is told who is not let in: into a workspace, to a change, or to the server at all.
//!
//! A refusal that belongs to one area is beside the code of that area.

use zettel_api::{ApiErrorCode, TokenScope};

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

    /// For an API token that asks for something that no token may do, whatever its scope.
    pub const TAKES_A_PERSON: Self = Self::new(
        ApiErrorCode::Forbidden,
        "an API token cannot do this, whatever its scope: sign in with a browser",
    );

    /// For a program that may only go into one space, and asks for something else.
    pub const CONFINED: Self =
        Self::new(ApiErrorCode::Forbidden, "this API token is for one space");

    /// For an AI client that would change something with a token that lets those only read. It says no scope, because that of the
    /// token is not what holds it back.
    pub const HELD_TO_READING: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this API token was made so that AI clients only read with it: make a new one in the settings of the workspace, \
         under \"API tokens\". That one does what its scope says, as far as you may yourself",
    );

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

/// For an API token whose scope is less than something takes. `$then` is what to do about it.
macro_rules! scope_too_small {
    ($needs:literal, $has:literal, $then:literal) => {
        Refusal::new(
            ApiErrorCode::Forbidden,
            concat!(
                "this takes an API token with the scope `",
                $needs,
                "`, and this one has the scope `",
                $has,
                "`",
                $then,
                " in the settings of the workspace, under \"API tokens\""
            ),
        )
    };
}

/// Whether a token with the scope `$has` may do what takes `$needs`, and if not, what its owner is told.
macro_rules! compared {
    ($needs:expr, $has:expr, $then:literal) => {{
        use TokenScope::{Admin, Full, Read, Write};
        match ($needs, $has) {
            (Read, Read | Write | Full | Admin)
            | (Write, Write | Full | Admin)
            | (Full, Full | Admin)
            | (Admin, Admin) => Ok(()),
            (Write, Read) => Err(scope_too_small!("write", "read", $then)),
            (Full, Read) => Err(scope_too_small!("full", "read", $then)),
            (Full, Write) => Err(scope_too_small!("full", "write", $then)),
            (Admin, Read) => Err(scope_too_small!("admin", "read", $then)),
            (Admin, Write) => Err(scope_too_small!("admin", "write", $then)),
            (Admin, Full) => Err(scope_too_small!("admin", "full", $then)),
        }
    }};
}

/// Whether a token with the scope `has` may do what takes `needs`, and nothing else is in the way.
pub(crate) const fn scope_is_enough(needs: TokenScope, has: TokenScope) -> Result<(), Refusal> {
    compared!(needs, has, ": make another one")
}

/// The same on one page or space. What its owner may do there is not known, because it was only asked how far they get with
/// this token. So nobody is told that another token is all they need.
pub(crate) const fn scope_is_enough_there(
    needs: TokenScope,
    has: TokenScope,
) -> Result<(), Refusal> {
    compared!(
        needs,
        has,
        ". Your own access to the page or space has to allow it as well: look at that before you make another token"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_that_is_too_small_is_told_with_the_one_that_is_enough() {
        for needs in TokenScope::ALL {
            for has in TokenScope::ALL {
                let refused = [scope_is_enough, scope_is_enough_there]
                    .map(|compare| compare(*needs, *has).err());
                for (refused, is_there) in refused.into_iter().zip([false, true]) {
                    assert_eq!(refused.is_none(), has >= needs, "{needs:?} {has:?}");
                    let Some(Refusal { code, message, .. }) = refused else {
                        continue;
                    };
                    assert_eq!(code, ApiErrorCode::Forbidden);
                    assert_eq!(message.contains("Your own access"), is_there, "{message}");
                    for (before, scope) in [("takes", needs), ("this one has", has)] {
                        let (_, after) = message.split_once(before).unwrap();
                        let named = after.split('`').nth(1).unwrap();
                        assert_eq!(named, scope.as_str(), "{message}");
                    }
                }
            }
        }
    }
}
