//! Who is calling, and what they prove it with.

mod cookie;
mod password;
mod principal;
mod scoped;
mod secret;

pub use cookie::{SessionCookie, SetCookie};
pub use password::{HashError, PasswordHasher};
pub use secret::{SessionSecret, random_bytes};

pub(crate) use principal::{AsInstanceAdmin, CurrentSession, MaybeSession, PresentedSession};
pub(crate) use scoped::{
    AnyMember, AnyMemberSession, FullMember, FullMemberSession, Scoped, WorkspaceAdmin,
    WorkspaceAdminSession, WorkspaceOwnerSession,
};
