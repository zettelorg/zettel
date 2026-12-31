//! What a script learns from how `ztl` ended. The numbers are part of the interface.

use std::process::ExitCode;

use reqwest::StatusCode;
use zettel_api::ApiErrorCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    Done,
    /// Anything without a number of its own.
    Other,
    /// Wrong use, whether `ztl` or the server says so.
    Usage,
    SignedOut,
    Forbidden,
    NotThere,
    /// It clashes with how things are now.
    Clash,
    /// Too many requests, a page that is busy or a file that does not come, and waiting did not help.
    TooFast,
    /// Network, TLS or time.
    NoAnswer,
    /// The server is older than the command.
    TooOld,
    /// The change was made before, by the same request, and not again. What it answered then is lost.
    DoneBefore,
    /// Somebody ended the program with SIGTERM. The number is the one that a shell shows for that.
    Stopped,
    /// The same for SIGINT.
    Interrupted,
}

impl Exit {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::Other => 1,
            Self::Usage => 2,
            Self::SignedOut => 3,
            Self::Forbidden => 4,
            Self::NotThere => 5,
            Self::Clash => 6,
            Self::TooFast => 7,
            Self::NoAnswer => 8,
            Self::TooOld => 9,
            Self::DoneBefore => 10,
            Self::Stopped => 143,
            Self::Interrupted => 130,
        }
    }

    pub(crate) const fn of_code(code: ApiErrorCode) -> Self {
        match code {
            ApiErrorCode::BadRequest
            | ApiErrorCode::PayloadTooLarge
            | ApiErrorCode::SearchTooBroad => Self::Usage,
            ApiErrorCode::Unauthenticated
            | ApiErrorCode::InvalidCredentials
            | ApiErrorCode::Reauthenticate
            | ApiErrorCode::PasswordSignInOff => Self::SignedOut,
            ApiErrorCode::Forbidden
            | ApiErrorCode::CrossOrigin
            | ApiErrorCode::WorkspacesByAdmins
            | ApiErrorCode::WorkspacesNotLetIn
            | ApiErrorCode::NotYourImport => Self::Forbidden,
            ApiErrorCode::NotFound | ApiErrorCode::LinkInvalid => Self::NotThere,
            ApiErrorCode::UnknownRoute | ApiErrorCode::MethodNotAllowed => Self::TooOld,
            ApiErrorCode::Conflict
            | ApiErrorCode::EmailTaken
            | ApiErrorCode::SlugTaken
            | ApiErrorCode::WorkspaceLimit
            | ApiErrorCode::LastOwner
            | ApiErrorCode::LastAdmin
            | ApiErrorCode::LastFullAccess
            | ApiErrorCode::InheritedAccessIsWider
            | ApiErrorCode::AccessWouldChange
            | ApiErrorCode::WouldBePublic
            | ApiErrorCode::PageTrashed
            | ApiErrorCode::TitleChanged
            | ApiErrorCode::ParentTrashed
            | ApiErrorCode::PageDamaged
            | ApiErrorCode::BodyChanged
            | ApiErrorCode::ValueChanged
            | ApiErrorCode::TooManyPages
            | ApiErrorCode::ImportRunning
            // Nothing is wrong with the file: the workspace is full.
            | ApiErrorCode::QuotaExceeded => Self::Clash,
            ApiErrorCode::AlreadyDone => Self::DoneBefore,
            ApiErrorCode::RateLimited | ApiErrorCode::PageBusy | ApiErrorCode::StillFetching => {
                Self::TooFast
            }
            ApiErrorCode::Internal => Self::Other,
            ApiErrorCode::OutcomeUnknown | ApiErrorCode::Unavailable => Self::NoAnswer,
        }
    }

    /// Whether a refusal that ends like this is about the request, so that nothing of it was done. The others are about
    /// the server, or about how often it was asked.
    pub(crate) const fn is_settled(self) -> bool {
        match self {
            Self::Usage
            | Self::SignedOut
            | Self::Forbidden
            | Self::NotThere
            | Self::Clash
            | Self::TooOld
            | Self::Done
            | Self::DoneBefore => true,
            Self::Other | Self::TooFast | Self::NoAnswer | Self::Stopped | Self::Interrupted => {
                false
            }
        }
    }

    /// For a code of a newer server, which this program does not know.
    pub(crate) const fn of_status(status: StatusCode) -> Self {
        match status.as_u16() {
            400 | 413 | 422 => Self::Usage,
            401 => Self::SignedOut,
            403 => Self::Forbidden,
            404 | 410 => Self::NotThere,
            405 => Self::TooOld,
            409 => Self::Clash,
            429 => Self::TooFast,
            502..=504 => Self::NoAnswer,
            _ => Self::Other,
        }
    }
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        Self::from(exit.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table that scripts rely on.
    const TABLE: &str = include_str!("../tests/exit-codes.txt");

    #[test]
    fn every_code_has_its_row() {
        let rows: String = ApiErrorCode::ALL
            .iter()
            .map(|code| format!("{} {}\n", Exit::of_code(*code).code(), code.as_str()))
            .collect();
        let mut rows: Vec<_> = rows.lines().collect();
        rows.sort_unstable();
        assert_eq!(rows, TABLE.lines().collect::<Vec<_>>());
    }

    #[test]
    fn a_code_nobody_knows_yet_is_judged_by_its_status() {
        for (status, want) in [
            (400, 2),
            (401, 3),
            (403, 4),
            (404, 5),
            (405, 9),
            (409, 6),
            (410, 5),
            (418, 1),
            (429, 7),
            (500, 1),
            (503, 8),
        ] {
            let status = StatusCode::from_u16(status).unwrap();
            assert_eq!(Exit::of_status(status).code(), want, "{status}");
        }
    }
}
