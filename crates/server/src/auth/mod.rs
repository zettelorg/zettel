//! Who is calling, and what they prove it with.

mod cookie;
mod ending;
mod password;
mod principal;
mod scoped;
mod secret;

pub use cookie::{HostCookie, SessionCookie, SetCookie};
pub use password::{HashError, HashingRoom, PasswordHasher};
pub use secret::random_bytes;

pub(crate) use ending::{CredentialEnd, credential_end, has_token, session_of};
pub(crate) use principal::{
    AsInstanceAdmin, AsWorkspaceMaker, Caller, CurrentProgram, CurrentSession, MaybeSession,
    NotAnswered, Presented, PresentedSession, ai_client, channel, presented, principal,
};
pub(crate) use scoped::{
    AnyMember, AnyMemberAsking, AnyMemberSession, AnyMemberWithFull, FullMember, FullMemberSession,
    FullMemberWithFull, PageScoped, Scoped, WorkspaceAdmin, WorkspaceAdminSession,
    WorkspaceOwnerSession,
};
