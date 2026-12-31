//! What to say when a change was made by a request before this one, whose answer went nowhere.

use serde_json::{Value, json};
use zettel_api::Made;
use zettel_ops::{Answer, Operation, Schemas};

use crate::aftermath::Aftermath;
use crate::client::{ClientError, Refusal};
use crate::output::{Form, note};
use crate::problem::Problem;

/// The route that a command was made from, if the document has it.
type Route<'a> = Option<(&'a Schemas, &'a Operation)>;

/// Says that a change is done, whose answer was lost before the same change was sent again. What was asked for is
/// done, so that is no failure, unless there was a secret in the answer: nobody has that, and no script may go on
/// as if it had.
///
/// Whoever reads JSON gets [`done`].
pub(crate) fn tell(
    refusal: Box<Refusal>,
    route: Route<'_>,
    form: Form,
    after: &Aftermath,
) -> Result<(), Problem> {
    if route.is_some_and(|(schemas, operation)| answers_a_secret(schemas, operation)) {
        return Err(Problem::Client(ClientError::Refused(refusal)));
    }
    let next = next(refusal.made, route);
    note(&format!(
        "ztl: it was done once, and its answer was lost on the way. {next}"
    ));
    match form {
        Form::Text => Ok(()),
        Form::Json => {
            // As the server sent it: of a newer one it can be something that this program does not know.
            let sent: Value = serde_json::from_str(&refusal.sent).unwrap_or_default();
            let written = form.answer(&done(&sent).to_string());
            written.map_err(|problem| after.unwritten(problem))
        }
    }
}

/// The answer about a change that was found done, in the place of the one that is lost. `told` is the body that says
/// `already_done`.
pub(crate) fn done(told: &Value) -> Value {
    json!({ "done": true, "made": told["made"] })
}

fn answers_a_secret(schemas: &Schemas, operation: &Operation) -> bool {
    match &operation.answer {
        Answer::Json(shape) => schemas.secret_in(shape.schema()).is_some(),
        Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => false,
    }
}

/// What somebody can do then. `route` is the one that the command was made from.
///
/// A secret that was in that answer is seen by nobody, so what it belongs to has to go.
pub(crate) fn next(made: Option<Made>, route: Route<'_>) -> String {
    let take_back = |what: &str, command: String| {
        format!(
            "Nobody has seen the secret of that {what}: take it back with `ztl {command}`, then make another"
        )
    };
    match made {
        Some(Made::Token { token_id }) => {
            take_back("token", format!("tokens revoke {}", token_id.0))
        }
        Some(Made::Invite { invite_id }) => {
            let id = invite_id.0;
            take_back(
                "invite",
                if route.is_some_and(|(_, operation)| is_about_a_page(operation)) {
                    format!("sharing revoke-guest-invite PAGE {id}")
                } else {
                    format!("invites revoke {id}")
                },
            )
        }
        // No program gets the address of a link, so there is nothing to take back from here.
        Some(Made::PublicLink { .. }) => ANOTHER_LINK.to_owned(),
        Some(
            it @ (Made::File { .. }
            | Made::Tag { .. }
            | Made::Import { .. }
            | Made::Page { .. }
            | Made::Copy { .. }
            | Made::Space { .. }
            | Made::Group { .. }
            | Made::Workspace { .. }
            | Made::AiConnection { .. }
            | Made::AiConversation { .. }
            | Made::Thread { .. }
            | Made::Comment { .. }
            | Made::Property { .. }
            | Made::Option { .. }
            | Made::View { .. }),
        ) => format!(
            "Do not repeat it: it is about the {} {}",
            it.kind(),
            it.id()
        ),
        Some(Made::Files { page_id, copied }) => {
            format!(
                "Do not repeat it: {copied} files were copied to the page {}",
                page_id.0
            )
        }
        None => unnamed(route).to_owned(),
    }
}

const ANOTHER_LINK: &str = "Nobody has seen the address of the link. In the browser, where the page is shared, copy \
                            it from the list of its links, or give the link a new address";

/// What it made has no id, or is gone, or the server could not say.
fn unnamed(route: Route<'_>) -> &'static str {
    let Some((schemas, operation)) = route else {
        return "Do not repeat it";
    };
    match operation.id.as_str() {
        "change_password" => return "Sign in with the new password: `ztl login --password`",
        "renew_public_link" => return ANOTHER_LINK,
        _ => {}
    }
    match &operation.answer {
        // A link and nothing else: it belongs to something that was there before, and has one at a time.
        Answer::Json(shape) if shape.schema().name() == "CopyableLink" => {
            "Nobody has seen the link that it made: repeat it for a new one, which takes its place"
        }
        Answer::Json(_) if answers_a_secret(schemas, operation) => {
            "Nobody has seen its secret, and another one does not take its place: if it is in the list, revoke \
             it"
        }
        Answer::Json(_)
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => "Do not repeat it",
    }
}

fn is_about_a_page(operation: &Operation) -> bool {
    operation.path.placeholders().any(|name| name == "page_id")
}

#[cfg(test)]
mod tests {
    use zettel_api::{
        ApiTokenId, CommentId, FileId, InviteId, PageId, PublicLinkId, TagId, ThreadId,
    };

    use super::*;
    use crate::{document, tree};

    #[test]
    fn a_secret_that_nobody_saw_is_taken_back_and_nothing_else_is_repeated() {
        let catalog = document::catalog().unwrap();
        let (invite_id, token_id) = (InviteId::generate(), ApiTokenId::generate());
        let (page_id, file_id, tag_id) =
            (PageId::generate(), FileId::generate(), TagId::generate());
        let (thread_id, comment_id) = (ThreadId::generate(), CommentId::generate());
        let invite = Some(Made::Invite { invite_id });
        for (id, made, want) in [
            (
                "create_page",
                Some(Made::Page { page_id }),
                format!("Do not repeat it: it is about the page {}", page_id.0),
            ),
            ("trash_page", None, "Do not repeat it".to_owned()),
            (
                "create_public_link",
                Some(Made::PublicLink {
                    public_link_id: PublicLinkId::generate(),
                }),
                "In the browser, where the page is shared, copy it from the list".to_owned(),
            ),
            (
                "renew_public_link",
                None,
                "In the browser, where the page is shared, copy it from the list".to_owned(),
            ),
            (
                "duplicate_page",
                Some(Made::Copy {
                    page_id,
                    skipped_restricted: 2,
                }),
                format!("about the copy {}", page_id.0),
            ),
            (
                "upload_file",
                Some(Made::File { file_id }),
                format!("about the file {}", file_id.0),
            ),
            (
                "copy_files",
                Some(Made::Files { page_id, copied: 3 }),
                format!("3 files were copied to the page {}", page_id.0),
            ),
            (
                "create_tag",
                Some(Made::Tag { tag_id }),
                format!("about the tag {}", tag_id.0),
            ),
            (
                "add_comment",
                Some(Made::Thread { thread_id }),
                format!("about the thread {}", thread_id.0),
            ),
            (
                "answer_thread",
                Some(Made::Comment { comment_id }),
                format!("about the comment {}", comment_id.0),
            ),
            ("tag_page", None, "Do not repeat it".to_owned()),
            ("create_group", None, "Do not repeat it".to_owned()),
            (
                "create_token",
                None,
                "if it is in the list, revoke it".to_owned(),
            ),
            (
                "create_invite",
                None,
                "if it is in the list, revoke it".to_owned(),
            ),
            ("change_password", None, "`ztl login --password`".to_owned()),
            (
                "create_token",
                Some(Made::Token { token_id }),
                format!("`ztl tokens revoke {}`", token_id.0),
            ),
            (
                "create_invite",
                invite,
                format!("`ztl invites revoke {}`", invite_id.0),
            ),
            (
                "create_guest_invite",
                invite,
                format!("`ztl sharing revoke-guest-invite PAGE {}`", invite_id.0),
            ),
            (
                "renew_invite_link",
                None,
                "repeat it for a new one".to_owned(),
            ),
            (
                "create_reset_link",
                None,
                "repeat it for a new one".to_owned(),
            ),
        ] {
            let operation = catalog.find(id).unwrap();
            let said = next(made, Some((catalog.schemas(), operation)));
            assert!(said.contains(&want), "{id}: {said}");
            for command in said.split('`').filter_map(|part| part.strip_prefix("ztl ")) {
                let command = command.replace("PAGE", &page_id.0.to_string());
                let words = ["ztl"].into_iter().chain(command.split(' '));
                let found = tree::command(&catalog).try_get_matches_from(words);
                assert!(found.is_ok(), "{command}");
            }
        }
    }
}
