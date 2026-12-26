//! What to say when a change was made by a request before this one, whose answer went nowhere.

use zettel_api::Made;
use zettel_ops::{Answer, Operation, Schemas};

/// What somebody can do then. `route` is the one that the command was made from.
///
/// A secret that was in that answer is seen by nobody, so what it belongs to has to go.
pub(crate) fn next(made: Option<Made>, route: Option<(&Schemas, &Operation)>) -> String {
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
        Some(
            it @ (Made::Page { .. }
            | Made::Space { .. }
            | Made::Group { .. }
            | Made::Workspace { .. }),
        ) => format!(
            "Do not repeat it: it is about the {} {}",
            it.kind(),
            it.id()
        ),
        None if route.is_some_and(|(schemas, operation)| shows_a_secret(schemas, operation)) => {
            "Nobody has seen the link that it made: repeat it for a new one, which takes its place"
                .to_owned()
        }
        None => "Do not repeat it".to_owned(),
    }
}

fn is_about_a_page(operation: &Operation) -> bool {
    operation.path.placeholders().any(|name| name == "page_id")
}

fn shows_a_secret(schemas: &Schemas, operation: &Operation) -> bool {
    match &operation.answer {
        Answer::Json(shape) => schemas.secret_in(shape.schema()).is_some(),
        Answer::Nothing | Answer::Bytes(_) | Answer::Socket | Answer::Redirect => false,
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::{ApiTokenId, InviteId, PageId};

    use super::*;
    use crate::{document, tree};

    #[test]
    fn a_secret_that_nobody_saw_is_taken_back_and_nothing_else_is_repeated() {
        let catalog = document::catalog().unwrap();
        let (invite_id, token_id) = (InviteId::generate(), ApiTokenId::generate());
        let page_id = PageId::generate();
        let invite = Some(Made::Invite { invite_id });
        for (id, made, want) in [
            (
                "create_page",
                Some(Made::Page { page_id }),
                format!("Do not repeat it: it is about the page {}", page_id.0),
            ),
            ("trash_page", None, "Do not repeat it".to_owned()),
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
