//! Links with which somebody chooses a new password.

use zettel_api::{EmailAddress, UserId};

use crate::InstanceAdmin;

/// Who makes a reset link, and for which account.
#[derive(Debug, Clone, Copy)]
pub enum ResetIssuer<'a> {
    Admin(&'a InstanceAdmin, UserId),
    /// Someone with access to the machine, for an admin who is locked out.
    CommandLine(&'a EmailAddress),
}
