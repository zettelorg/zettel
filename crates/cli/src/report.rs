//! How a command that failed says so.

use clap::error::ErrorKind;
use zettel_api::ApiErrorCode;
use zettel_ops::{Operation, Schemas};

use crate::arguments::how_to_say;
use crate::client::{ClientError, Code, Refusal};
use crate::done_before;
use crate::exit::Exit;
use crate::output::{self, Form};
use crate::problem::{Problem, checked};
use crate::text::Clean;

/// For a change of which nobody says whether it was made.
pub(crate) const LOOK_FIRST: &str =
    "It may have been done: check first, and do not simply repeat it";

/// Says on standard error what went wrong. `route` is the one that the command was made from.
pub(crate) fn failure(
    problem: &Problem,
    form: Form,
    route: Option<(&Schemas, &Operation)>,
) -> Exit {
    let refusal = error(problem).and_then(ClientError::refusal);
    match (form, refusal) {
        (Form::Json, Some(refusal)) => output::note_json(&refusal.sent),
        (Form::Json, None) | (Form::Text, _) => output::note(&line(problem, route)),
    }
    problem.exit()
}

fn error(problem: &Problem) -> Option<&ClientError> {
    match problem {
        Problem::Client(error) | Problem::Unsure { error, .. } => Some(error),
        Problem::Usage(_)
        | Problem::SignedOut(_)
        | Problem::Declined
        | Problem::Unseen { .. }
        | Problem::Here { .. }
        | Problem::Other(_) => None,
    }
}

/// What went wrong, and what somebody can do about it.
pub(crate) fn line(problem: &Problem, route: Option<(&Schemas, &Operation)>) -> String {
    let said = match error(problem).map(ClientError::last) {
        Some(ClientError::Refused(refusal) | ClientError::OtherVersion { refusal, .. }) => {
            said(refusal, route)
        }
        Some(_) | None => problem.to_string(),
    };
    let next = match problem {
        Problem::Unsure { check, .. } => Some(format!("{LOOK_FIRST}{}", checked(check.as_deref()))),
        Problem::Client(ClientError::Refused(refusal)) if refusal.is_done() => {
            Some(done_before::next(refusal.made, route))
        }
        Problem::Client(ClientError::OtherVersion { server_version, .. }) => Some(format!(
            "The server is another version, {}, and this ztl is {}: they may not say the same in the same way. Use the \
             ztl of the server's version",
            Clean::line(server_version).cut(100).as_str(),
            crate::VERSION
        )),
        Problem::Client(error) => next_step(error).map(str::to_owned),
        Problem::Usage(_)
        | Problem::SignedOut(_)
        | Problem::Declined
        | Problem::Unseen { .. }
        | Problem::Here { .. }
        | Problem::Other(_) => None,
    };
    let next = next.map_or_else(String::new, |next| format!(". {next}"));
    format!("ztl: {said}{next}")
}

/// The words of the server, which can be of any length.
fn said(refusal: &Refusal, route: Option<(&Schemas, &Operation)>) -> String {
    let cut = |text: &str, max| Clean::line(text).cut(max).as_str().to_owned();
    let field = refusal.field.as_deref().map(|field| {
        let how = route.and_then(|(schemas, operation)| how_to_say(schemas, operation, field));
        format!(" ({})", how.unwrap_or_else(|| cut(field, 100)))
    });
    let (code, message) = (cut(refusal.code.as_str(), 100), cut(&refusal.message, 1000));
    format!("{code}: {message}{}", field.unwrap_or_default())
}

fn next_step(error: &ClientError) -> Option<&'static str> {
    match error {
        ClientError::Refused(refusal) => after_refusal(refusal),
        ClientError::Unreachable { loss, .. } => Some(if loss.may_have_arrived() {
            "Try again"
        } else {
            "Nothing was sent: check the address and try again"
        }),
        ClientError::TooOld { .. }
        | ClientError::OtherVersion { .. }
        | ClientError::Foreign { .. }
        | ClientError::Redirected { .. }
        | ClientError::TooLarge { .. }
        | ClientError::NotUnderstood { .. }
        | ClientError::Path(_)
        | ClientError::NoRoute(_)
        | ClientError::NoClient(_)
        | ClientError::Unreadable { .. }
        // `Problem::Unsure` has said more than this.
        | ClientError::Repeated(_) => None,
    }
}

/// What somebody can do about it, where the server's own words do not say.
fn after_refusal(refusal: &Refusal) -> Option<&'static str> {
    let Code::Known(code) = refusal.code else {
        return Some("This ztl does not know that error: it may be older than the server");
    };
    match code {
        ApiErrorCode::Unauthenticated => {
            Some("The token or session has ended or was taken back: `ztl login`")
        }
        ApiErrorCode::Reauthenticate => Some("Sign in again with `ztl login --password`"),
        ApiErrorCode::PasswordSignInOff => {
            Some("Make an API token in the browser and use `ztl login`")
        }
        ApiErrorCode::CrossOrigin => {
            Some("Use the address of the server that is in its ZETTEL_PUBLIC_URL")
        }
        ApiErrorCode::Forbidden => Some("`ztl whoami` says what you may do"),
        ApiErrorCode::NotFound => Some("It may also be that you cannot see it"),
        ApiErrorCode::AccessWouldChange => {
            Some("If other people may see it there, repeat it with --access-change accept")
        }
        ApiErrorCode::WouldBePublic => Some(
            "If anybody with the link may read it, repeat it with --public accept. A token cannot agree to that",
        ),
        ApiErrorCode::TitleChanged => {
            Some("Look at the page with `ztl pages get`, then say that title with --expected-titles")
        }
        ApiErrorCode::InheritedAccessIsWider => {
            Some("Restrict the page first, with `ztl sharing restrict-page`")
        }
        ApiErrorCode::BodyChanged => {
            Some("Read the page again, and make the change to the version it has now")
        }
        ApiErrorCode::ValueChanged => {
            Some(
                "Read what is there now, and say that as what may be replaced. For a page: --expected-icon or --expected-other-names. For a property of one: --expected.seen, as empty, text with --expected.text, or url with --expected.url",
            )
        }
        ApiErrorCode::PageDamaged => {
            Some("Whoever can edit the page can recover it, in the browser")
        }
        ApiErrorCode::ImportRunning => Some("Try again when that import is done"),
        ApiErrorCode::Internal => Some("The server's log has the reason"),
        // After a change, `Problem::Unsure` has said more than this.
        ApiErrorCode::OutcomeUnknown
        | ApiErrorCode::Unavailable
        | ApiErrorCode::RateLimited
        | ApiErrorCode::PageBusy
        | ApiErrorCode::StillFetching => Some("Try again later"),
        ApiErrorCode::BadRequest
        | ApiErrorCode::NotYourImport
        // Its own words say what to do.
        | ApiErrorCode::SearchTooBroad
        | ApiErrorCode::InvalidCredentials
        | ApiErrorCode::UnknownRoute
        | ApiErrorCode::MethodNotAllowed
        | ApiErrorCode::Conflict
        // `done_before` says more.
        | ApiErrorCode::AlreadyDone
        | ApiErrorCode::EmailTaken
        | ApiErrorCode::SlugTaken
        // Their own words say what to do.
        | ApiErrorCode::WorkspacesByAdmins
        | ApiErrorCode::WorkspacesNotLetIn
        | ApiErrorCode::WorkspaceLimit
        | ApiErrorCode::LastOwner
        | ApiErrorCode::LastAdmin
        | ApiErrorCode::LastFullAccess
        | ApiErrorCode::PageTrashed
        | ApiErrorCode::ParentTrashed
        | ApiErrorCode::TooManyPages
        | ApiErrorCode::LinkInvalid
        | ApiErrorCode::PayloadTooLarge
        | ApiErrorCode::QuotaExceeded => None,
    }
}

/// Help and the version are results. Everything else that clap says is about wrong use.
pub(crate) fn not_a_command(said: &clap::Error) -> Result<Exit, Problem> {
    let text = said.render().to_string();
    if said.use_stderr() {
        output::notes(&text.replacen("error: ", "ztl: ", 1));
        if said.kind() == ErrorKind::UnknownArgument {
            output::note(
                "If this was meant as the value of a flag, join them with =, as in --name=-x",
            );
        }
        return Ok(Exit::Usage);
    }
    output::lines(&text)?;
    Ok(Exit::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document, tree};

    #[test]
    fn every_command_in_a_message_is_there() {
        let tree = tree::command(&document::catalog().unwrap());
        for code in ApiErrorCode::ALL {
            let refusal = Refusal {
                code: Code::Known(*code),
                message: String::new(),
                field: None,
                made: None,
                status: reqwest::StatusCode::CONFLICT,
                sent: String::new(),
            };
            let step = after_refusal(&refusal).unwrap_or_default();
            for command in step.split('`').filter_map(|part| part.strip_prefix("ztl ")) {
                let mut words = command.split(' ').take_while(|word| !word.starts_with('-'));
                let found = words.try_fold(&tree, |at, word| at.find_subcommand(word));
                assert!(found.is_some(), "{command}");
            }
        }
    }
}
