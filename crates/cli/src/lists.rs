//! Which command lists what: where an id comes from, and what to look at after a change.

use std::collections::BTreeMap;

use zettel_ops::{
    Answer, Catalog, Group, Kind, Method, Operation, Place, SchemaRef, Schemas, Shape,
};

use crate::tree::{is_in_workspace, is_ordinary};

/// The type of what is in the list that an operation answers with.
pub(crate) fn items(schemas: &Schemas, operation: &Operation) -> Option<SchemaRef> {
    match &operation.answer {
        Answer::Json(Shape::List(items)) => Some(items.clone()),
        Answer::Json(Shape::Part { whole, items, .. }) => {
            let fields = schemas.fields(whole)?.all.into_iter();
            let list = fields.into_iter().find(|field| field.name == *items)?;
            let Kind::List(item) = list.kind else {
                return None;
            };
            let Kind::Fields(item) = *item else {
                return None;
            };
            Some(item)
        }
        Answer::Json(Shape::One(_))
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => None,
    }
}

/// Whether the command only reads and has to be told nothing but what is in its path.
pub(crate) fn is_simple_read(operation: &Operation) -> bool {
    let mut parameters = operation.parameters.iter();
    let needs_more = parameters.any(|it| it.required && it.place == Place::Query);
    operation.method == Method::Get && is_ordinary(operation) && !needs_more
}

/// For each type of id the command that lists what has them, `ztl spaces list`.
pub(crate) struct Lists {
    /// Apart for what is in a workspace and what is on the whole server: the people of the one are not
    /// those of the other.
    by_type: BTreeMap<(String, bool), List>,
}

/// A command that lists something.
#[derive(Debug, Clone)]
struct List {
    rank: Rank,
    group: Group,
    command: String,
}

/// Which of several lists is the one that somebody means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    /// It is about these things, and does not only mention them.
    is_own: bool,
    /// How many routes answer with what is in the list. A list of what is in the trash is rarely meant.
    uses: usize,
}

impl Lists {
    pub(crate) fn new(catalog: &Catalog) -> Self {
        let schemas = catalog.schemas();
        let mut by_type = BTreeMap::new();
        let needs_id = |it: &&Operation| it.path.placeholders().any(|name| name != "workspace_id");
        let operations = catalog.operations().iter();
        for operation in operations.filter(|it| is_simple_read(it) && !needs_id(it)) {
            let Some(item) = items(schemas, operation) else {
                continue;
            };
            let uses = uses(catalog, &item);
            let group = &operation.group;
            let command = format!("ztl {group} {}", operation.verb);
            let fields = schemas.fields(&item);
            for field in fields.into_iter().flat_map(|fields| fields.all) {
                let Kind::Id(of) = field.kind else {
                    continue;
                };
                let is_own = field.name == "id";
                let new = List {
                    rank: Rank { is_own, uses },
                    group: group.clone(),
                    command: command.clone(),
                };
                let key = (of.name().to_owned(), is_in_workspace(operation));
                let best = by_type.entry(key).or_insert_with(|| new.clone());
                if new.rank > best.rank {
                    *best = new;
                }
            }
        }
        Self { by_type }
    }

    /// The command that shows ids of this type, for an operation in a workspace or outside.
    pub(crate) fn of(&self, id: &SchemaRef, operation: &Operation) -> Option<&str> {
        self.list(id, operation).map(|list| list.command.as_str())
    }

    /// The same, if it is a command of the operation's own group. One of another group can be for other people: only an
    /// admin of the server lists every workspace, and others make one too.
    pub(crate) fn beside(&self, id: &SchemaRef, operation: &Operation) -> Option<&str> {
        let list = self.list(id, operation)?;
        (list.group == operation.group).then_some(list.command.as_str())
    }

    fn list(&self, id: &SchemaRef, operation: &Operation) -> Option<&List> {
        let key = (id.name().to_owned(), is_in_workspace(operation));
        self.by_type.get(&key)
    }
}

/// How many routes answer with this type, alone or in something else.
fn uses(catalog: &Catalog, item: &SchemaRef) -> usize {
    let answers = catalog
        .operations()
        .iter()
        .filter_map(|it| match &it.answer {
            Answer::Json(shape) => Some(shape.schema()),
            Answer::Nothing
            | Answer::Bytes(_)
            | Answer::Events(_)
            | Answer::Socket
            | Answer::Redirect => None,
        });
    answers
        .filter(|answer| catalog.schemas().reachable(answer).contains(item))
        .count()
}

#[cfg(test)]
mod tests {
    use zettel_ops::Named;

    use super::*;
    use crate::document;

    #[test]
    fn an_id_comes_from_a_list() {
        let catalog = document::catalog().unwrap();
        let lists = Lists::new(&catalog);
        for (id, parameter, want) in [
            ("delete_space", "space_id", Some("ztl spaces list")),
            ("delete_group", "group_id", Some("ztl groups list")),
            ("add_group_member", "user_id", Some("ztl members list")),
            ("change_account", "user_id", Some("ztl admin list-accounts")),
            ("delete_page", "page_id", Some("ztl pages list-tree")),
            ("revoke_token", "token_id", Some("ztl tokens list")),
            ("end_session", "session_id", Some("ztl me list-sessions")),
            (
                "take_over_orphan",
                "access_list_id",
                Some("ztl sharing list-orphans"),
            ),
        ] {
            let operation = catalog.find(id).unwrap();
            let mut parameters = operation.parameters.iter();
            let parameter = parameters.find(|it| it.name == parameter).unwrap();
            let (Named::One(schema) | Named::List(schema)) = &parameter.value;
            assert_eq!(lists.of(schema, operation), want, "{id}");
        }
    }
}
