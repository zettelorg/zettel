//! What to say when the answer to a request is lost: after a read it can be repeated, after anything else
//! somebody has to look first.

use zettel_ops::{Answer, Catalog, Effect, Method, Operation, Place, Shape};

use crate::arguments::WORKSPACE;
use crate::client::ClientError;
use crate::path::Segment;
use crate::problem::Problem;
use crate::tree::is_ordinary;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Aftermath {
    /// Nothing changes, however often it is done.
    Harmless,
    /// `check` is the command that shows whether it was done.
    Changed { check: Option<String> },
}

impl Aftermath {
    pub(crate) fn of(catalog: &Catalog, operation: &Operation, path: &[(&str, Segment)]) -> Self {
        match operation.effect {
            Effect::Read => Self::Harmless,
            Effect::Add | Effect::Change | Effect::Share | Effect::Destroy => Self::Changed {
                check: check(catalog, operation, path),
            },
        }
    }

    /// For a request that brought no answer to use.
    pub(crate) fn unanswered(&self, error: ClientError) -> Problem {
        match self {
            Self::Changed { check } if error.may_be_done() => Problem::Unsure {
                error,
                check: check.clone(),
            },
            Self::Changed { .. } | Self::Harmless => Problem::Client(error),
        }
    }

    /// For an answer that could not be written.
    pub(crate) fn unwritten(&self, problem: Problem) -> Problem {
        match self {
            Self::Changed { check } => Problem::Unseen {
                why: Box::new(problem),
                check: check.clone(),
            },
            Self::Harmless => problem,
        }
    }
}

/// The command that shows what `operation` changes: the nearest one that reads on the way up its path, else
/// the one that lists everything of its kind.
fn check(catalog: &Catalog, operation: &Operation, path: &[(&str, Segment)]) -> Option<String> {
    let mut at = operation.path.as_str();
    while let Some((above, _)) = at.rsplit_once('/') {
        if let Some(found) = reads(catalog, operation).find(|it| it.path.as_str() == at) {
            return Some(line(found, path));
        }
        at = above;
    }
    let all = reads(catalog, operation).find(|it| {
        let is_long = matches!(it.answer, Answer::Json(Shape::Part { .. }));
        is_long && it.path.placeholders().all(|name| name == WORKSPACE)
    });
    all.map(|it| line(it, path))
}

/// The commands of the same group that only read and need nothing but what is in the path.
fn reads<'a>(catalog: &'a Catalog, like: &Operation) -> impl Iterator<Item = &'a Operation> {
    let group = like.group.clone();
    let needs_more = |it: &Operation| {
        let mut parameters = it.parameters.iter();
        parameters.any(|parameter| parameter.required && parameter.place == Place::Query)
    };
    let operations = catalog.operations().iter();
    operations.filter(move |it| {
        it.group == group && it.method == Method::Get && is_ordinary(it) && !needs_more(it)
    })
}

/// How to say a command that needs only what is in its path.
fn line(operation: &Operation, path: &[(&str, Segment)]) -> String {
    let mut words = vec!["ztl", operation.group.as_str(), &operation.verb];
    for name in operation
        .path
        .placeholders()
        .filter(|name| *name != WORKSPACE)
    {
        let value = path.iter().find(|(given, _)| *given == name);
        words.extend(value.map(|(_, value)| value.as_str()));
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document;

    #[test]
    fn there_is_a_command_to_look_with() {
        let catalog = document::catalog().unwrap();
        for (id, want) in [
            ("create_group", Some("ztl groups list")),
            ("rename_group", Some("ztl groups list")),
            ("add_group_member", Some("ztl groups list")),
            ("create_page", Some("ztl pages list-tree")),
            ("move_page", Some("ztl pages get 7")),
            ("delete_page", Some("ztl pages get 7")),
            ("set_page_access", Some("ztl sharing page-access 7")),
            ("create_token", Some("ztl tokens list")),
            ("delete_space", Some("ztl spaces list")),
            ("change_member_role", Some("ztl members list")),
            ("rename_workspace", Some("ztl workspaces get")),
            ("change_password", None),
        ] {
            let operation = catalog.find(id).unwrap();
            let names = operation.path.placeholders();
            let path: Vec<_> = names
                .map(|name| (name, Segment::new("7").unwrap()))
                .collect();
            let check = want.map(str::to_owned);
            let found = Aftermath::of(&catalog, operation, &path);
            assert_eq!(found, Aftermath::Changed { check }, "{id}");
        }
        let read = catalog.find("list_groups").unwrap();
        assert_eq!(Aftermath::of(&catalog, read, &[]), Aftermath::Harmless);
    }
}
