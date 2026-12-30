//! What a failed request answers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::Made;
use crate::words::words;

/// The JSON body of every non-2xx API response.
///
/// Clients branch on `code`; `message` is for humans and logs and may change
/// without notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ApiErrorBody {
    pub code: ApiErrorCode,
    pub message: String,
    /// The part of the request the error is about, when it is about one: the name of a field, or a
    /// path such as `account.email`. With `bad_request` there is always one: also a name in the path or the query, a
    /// header, or `body` for all of it.
    pub field: Option<String>,
    /// With `already_done`: what the change made, if it made something and you can still see it. With any other code: what
    /// is there although the request failed, such as a file that is stored and that its page could not show.
    pub made: Option<Made>,
}

/// Machine-readable reason for a failed request. Each code maps to exactly one
/// HTTP status. Add variants as new failure modes appear; the UI handles every
/// code exhaustively, so a new variant breaks `tsc` until it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    /// 400: the request was malformed or failed validation, or a file came too slowly. Nothing was changed.
    BadRequest,
    /// 401: no valid session or token.
    Unauthenticated,
    /// 401: wrong email or password.
    InvalidCredentials,
    /// 403: the caller may know about it, but may not do this.
    Forbidden,
    /// 403: this needs a recent sign-in. Sign in again, then repeat it.
    Reauthenticate,
    /// 403: the password is right, but this account has to sign in through the provider.
    PasswordSignInOff,
    /// 403: a browser sent this from another site.
    CrossOrigin,
    /// 403: on this server only its admins make workspaces.
    WorkspacesByAdmins,
    /// 403: the admins of this server have not let the caller in as more than a guest, and only whom they have
    /// makes workspaces.
    WorkspacesNotLetIn,
    /// 404: it does not exist, or the caller may not know that it does.
    NotFound,
    /// 404: no route of this server has this address. A client that knows the route is newer.
    UnknownRoute,
    /// 405: the address exists, but not for this method. `Allow` lists the ones it has.
    MethodNotAllowed,
    /// 409: it clashes with the current state.
    Conflict,
    /// 409: this very change was made before. The request came twice with one `Change-Key`, and the second
    /// time nothing was changed. What was asked for is done, and the first answer cannot be had again.
    AlreadyDone,
    /// 409: another account has this email address.
    EmailTaken,
    /// 409: another workspace has this address.
    SlugTaken,
    /// 409: the caller has made as many workspaces as one person may have made here.
    WorkspaceLimit,
    /// 409: the workspace would have no owner.
    LastOwner,
    /// 409: the server would have no enabled admin.
    LastAdmin,
    /// 409: nobody would have full access.
    LastFullAccess,
    /// 409: the grant would not reduce access, because more is inherited.
    /// Restrict the page instead.
    InheritedAccessIsWider,
    /// 409: the move changes who can see the page. Ask, then repeat it with
    /// consent.
    AccessWouldChange,
    /// 409: anybody could read the page afterwards, without an account, by the public link of a page above it. Ask,
    /// then repeat it with `public=accept`. A program cannot agree to that.
    WouldBePublic,
    /// 409: the page or its destination is in the trash.
    PageTrashed,
    /// 409: the page has a title by now that the change did not expect. Read it, then decide.
    TitleChanged,
    /// 409: the cell holds another text by now than the change expected, or the page has another icon or other names. Read
    /// it, then decide.
    ValueChanged,
    /// 409: more pages than can go to another space, or get other readers, at once: the page has too many below it.
    TooManyPages,
    /// 409: the page's old place is gone, so restoring it needs a new one.
    ParentTrashed,
    /// 409: the content of the page cannot be read any more. The last version that can is offered.
    PageDamaged,
    /// 409: the content of the page is not the version that was to be replaced. Read it again.
    BodyChanged,
    /// 409: one import at a time.
    ImportRunning,
    /// 403: only whoever uploaded an import can start it. An admin can see it and cancel it.
    NotYourImport,
    /// 410: a setup, invite or reset link that is unknown, used or expired.
    /// One code for all three, so an answer gives nothing away.
    LinkInvalid,
    /// 413: the request body is too large.
    PayloadTooLarge,
    /// 413: the workspace has no room for the file.
    QuotaExceeded,
    /// 422: the search matches too much to look through. Add a word or a filter.
    SearchTooBroad,
    /// 429: too many attempts. `Retry-After` says how many seconds to wait.
    RateLimited,
    /// 429: the page is saving other changes, or is being read again. Nothing was changed: send the same again
    /// after the seconds in `Retry-After`.
    PageBusy,
    /// 429: a file that this server fetches for the request has not come yet. Nothing was written: send the same request
    /// again, which waits for that file.
    StillFetching,
    /// 500: the server failed; the details are in the server log, not here.
    Internal,
    /// 504: the change was sent to the database, and no answer came in time. It may be stored. Look
    /// before you send it again.
    OutcomeUnknown,
    /// 503: a dependency (the database) is unreachable or too slow; retrying
    /// later can succeed.
    Unavailable,
}

words! {
    ApiErrorCode {
        BadRequest = "bad_request",
        Unauthenticated = "unauthenticated",
        InvalidCredentials = "invalid_credentials",
        Forbidden = "forbidden",
        Reauthenticate = "reauthenticate",
        PasswordSignInOff = "password_sign_in_off",
        CrossOrigin = "cross_origin",
        WorkspacesByAdmins = "workspaces_by_admins",
        WorkspacesNotLetIn = "workspaces_not_let_in",
        NotFound = "not_found",
        UnknownRoute = "unknown_route",
        MethodNotAllowed = "method_not_allowed",
        Conflict = "conflict",
        AlreadyDone = "already_done",
        EmailTaken = "email_taken",
        SlugTaken = "slug_taken",
        WorkspaceLimit = "workspace_limit",
        LastOwner = "last_owner",
        LastAdmin = "last_admin",
        LastFullAccess = "last_full_access",
        InheritedAccessIsWider = "inherited_access_is_wider",
        AccessWouldChange = "access_would_change",
        WouldBePublic = "would_be_public",
        PageTrashed = "page_trashed",
        TitleChanged = "title_changed",
        ValueChanged = "value_changed",
        TooManyPages = "too_many_pages",
        ParentTrashed = "parent_trashed",
        PageDamaged = "page_damaged",
        BodyChanged = "body_changed",
        ImportRunning = "import_running",
        NotYourImport = "not_your_import",
        LinkInvalid = "link_invalid",
        PayloadTooLarge = "payload_too_large",
        QuotaExceeded = "quota_exceeded",
        SearchTooBroad = "search_too_broad",
        RateLimited = "rate_limited",
        PageBusy = "page_busy",
        StillFetching = "still_fetching",
        Internal = "internal",
        OutcomeUnknown = "outcome_unknown",
        Unavailable = "unavailable",
    }
}

/// Fields of a request that are right by themselves and wrong together. It goes out as `bad_request` about `field`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WrongField {
    /// The field to change, by the name that it has in the request.
    pub field: &'static str,
    /// What to do about it.
    pub message: &'static str,
}

/// The same for a request that has a list as well, each item of which is right or wrong by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WrongBody {
    #[error(transparent)]
    Field(#[from] WrongField),
    #[error("{wrong}")]
    Item {
        list: &'static str,
        /// Counted from 0.
        number: usize,
        wrong: WrongField,
    },
}

impl WrongBody {
    /// The field to change, by where it is in the request: `files[2].url`.
    #[must_use]
    pub fn field(&self) -> String {
        match self {
            Self::Field(wrong) => wrong.field.to_owned(),
            Self::Item {
                list,
                number,
                wrong,
            } => format!("{list}[{number}].{}", wrong.field),
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ApiErrorBody::export_all(config)
}
