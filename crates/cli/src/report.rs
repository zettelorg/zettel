//! How a command that failed says so.

use zettel_api::ApiErrorCode;
use zettel_ops::{Operation, Schemas};

use crate::arguments::how_to_say;
use crate::client::{ClientError, Code, Refusal};
use crate::exit::Exit;
use crate::output::{self, Form};
use crate::problem::Problem;

/// Says on standard error what went wrong. `route` is the one that the command was made from.
pub(crate) fn failure(
    problem: &Problem,
    form: Form,
    route: Option<(&Schemas, &Operation)>,
) -> Exit {
    let refusal = match problem {
        Problem::Client(error) => error.refusal(),
        Problem::Usage(_)
        | Problem::SignedOut(_)
        | Problem::Declined
        | Problem::Here { .. }
        | Problem::Other(_) => None,
    };
    match (form, refusal) {
        (Form::Json, Some(refusal)) => output::note_json(&refusal.sent),
        (Form::Json, None) | (Form::Text, _) => output::note(&line(problem, route)),
    }
    problem.exit()
}

/// What went wrong, and what somebody can do about it.
pub(crate) fn line(problem: &Problem, route: Option<(&Schemas, &Operation)>) -> String {
    let Problem::Client(ClientError::Refused(refusal)) = problem else {
        return format!("ztl: {problem}");
    };
    let about = refusal.field.as_ref().map(|field| {
        let how = route.and_then(|(schemas, operation)| how_to_say(schemas, operation, field));
        format!(" ({})", how.unwrap_or_else(|| field.clone()))
    });
    let next = next_step(refusal).map(|step| format!(". {step}"));
    format!(
        "ztl: {problem}{}{}",
        about.unwrap_or_default(),
        next.unwrap_or_default()
    )
}

/// What somebody can do about it, where the server's own words do not say.
fn next_step(refusal: &Refusal) -> Option<&'static str> {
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
        ApiErrorCode::InheritedAccessIsWider => Some("Restrict the page first"),
        ApiErrorCode::Internal => Some("The server's log has the reason"),
        ApiErrorCode::Unavailable | ApiErrorCode::RateLimited => Some("Try again later"),
        ApiErrorCode::BadRequest
        | ApiErrorCode::InvalidCredentials
        | ApiErrorCode::UnknownRoute
        | ApiErrorCode::MethodNotAllowed
        | ApiErrorCode::Conflict
        | ApiErrorCode::EmailTaken
        | ApiErrorCode::SlugTaken
        | ApiErrorCode::LastOwner
        | ApiErrorCode::LastAdmin
        | ApiErrorCode::LastFullAccess
        | ApiErrorCode::PageTrashed
        | ApiErrorCode::ParentTrashed
        | ApiErrorCode::LinkInvalid
        | ApiErrorCode::PayloadTooLarge => None,
    }
}

/// Help and the version are results. Everything else that clap says is about wrong use.
pub(crate) fn not_a_command(said: &clap::Error) -> Result<Exit, Problem> {
    let text = said.render().to_string();
    if said.use_stderr() {
        output::notes(&text.replacen("error: ", "ztl: ", 1));
        return Ok(Exit::Usage);
    }
    output::lines(&text)?;
    Ok(Exit::Done)
}
