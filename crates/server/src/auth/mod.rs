//! Who is calling, and what they prove it with.

mod cookie;
mod password;
mod principal;
mod secret;

pub use cookie::{SessionCookie, SetCookie};
pub use password::{HashError, PasswordHasher};
pub use secret::{SessionSecret, random_bytes};

pub(crate) use principal::{CurrentSession, MaybeSession};
