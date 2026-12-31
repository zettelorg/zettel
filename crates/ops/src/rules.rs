//! What every route has to keep to, so that a command and a tool can be made from it.

use std::collections::BTreeMap;

use crate::effect::{Effect, Exposure, Level, Reason, TokenNeed, Wish};
use crate::operation::{Answer, Body, Method, Named, Operation, Parameter, Place, Shape};
use crate::problem::{Broken, Problem};
use crate::schema::{SchemaRef, Schemas};

/// What the name of an operation begins with.
const VERBS: [&str; 44] = [
    "accept",
    "add",
    "answer",
    "cancel",
    "change",
    "claim",
    "confirm",
    "copy",
    "create",
    "delete",
    "disconnect",
    "download",
    "drop",
    "duplicate",
    "end",
    "fetch",
    "finish",
    "get",
    "inherit",
    "list",
    "move",
    "open",
    "preview",
    "read",
    "rebuild",
    "record",
    "recover",
    "remove",
    "rename",
    "renew",
    "reset",
    "restore",
    "restrict",
    "revoke",
    "search",
    "set",
    "start",
    "tag",
    "take",
    "trash",
    "untag",
    "upload",
    "watch",
    "write",
];

/// Whoever sends one of these decides who can see or do what.
const SHARING: [&str; 6] = [
    "AccessLevel",
    "GivenLevel",
    "Grantee",
    "GuestLevel",
    "InviteRole",
    "WorkspaceRole",
];

/// The tools that every AI client has in front of it. More of them make it choose worse.
pub(crate) const MAX_CORE: usize = 15;

/// The one route that no client of ours calls.
pub(crate) const PROVIDERS_ROUTE: &str = "POST /api/auth/sso/{provider}/logout";

pub(crate) fn name(id: &str) -> Option<Broken> {
    let is_word = |word: &str| {
        let mut letters = word.bytes();
        !word.is_empty() && letters.all(|it| it.is_ascii_lowercase() || it.is_ascii_digit())
    };
    let is_named = id
        .split_once('_')
        .is_some_and(|(verb, object)| VERBS.contains(&verb) && object.split('_').all(is_word));
    (!is_named).then_some(Broken::Name)
}

/// `summary` is on one line.
pub(crate) fn summary(summary: &str) -> Option<Broken> {
    let is_one_sentence = summary.ends_with('.') && !summary.contains(". ");
    (!is_one_sentence || summary.chars().count() > 200).then_some(Broken::Summary)
}

/// `{group_id}` is a `GroupId`, `{token_id}` an `ApiTokenId` and `{parent_page_id}` a `PageId`. All ids look alike, so nothing else would
/// notice another one.
pub(crate) fn id_type(parameter: &Parameter) -> Option<Broken> {
    let stem = parameter.name.strip_suffix("_id")?;
    let capital = |word: &str| {
        let (first, rest) = word.split_at_checked(1)?;
        Some(first.to_ascii_uppercase() + rest)
    };
    let wanted: String = stem.split('_').filter_map(capital).collect::<String>() + "Id";
    let fits = match &parameter.value {
        Named::One(schema) => schema.name().ends_with(&wanted) || wanted.ends_with(schema.name()),
        Named::List(_) => false,
    };
    (!fits).then(|| Broken::IdType {
        name: parameter.name.clone(),
        wanted,
    })
}

/// The rules for a route by itself, once it is read.
pub(crate) fn alone(operation: &Operation, wish: Option<Wish>, schemas: &Schemas) -> Vec<Broken> {
    let mut broken: Vec<_> = (operation.parameters.iter())
        .filter_map(description)
        .collect();
    broken.extend(needs_deprecated(operation, schemas));
    broken.extend(shares(operation, schemas));
    broken.extend(answers_after_share(operation));
    broken.extend(answers_a_change(operation));
    broken.extend(deletes(operation));
    broken.extend(lists(operation));
    broken.extend(token_of_a_change(operation));
    broken.extend(in_space(operation));
    broken.extend(secret(operation, schemas));
    broken.extend(secret_of_a_get(operation, schemas));
    broken.extend(wish.and_then(|wish| not_as_wished(wish, operation.tool)));
    broken
}

fn not_as_wished(wish: Wish, tool: Exposure) -> Option<Broken> {
    let (is_so, broken) = match wish {
        Wish::Core => (tool == Exposure::Core, Broken::Core),
        Wish::Off => (tool == Exposure::Off(Reason::InAnother), Broken::Off),
    };
    (!is_so).then_some(broken)
}

fn description(parameter: &Parameter) -> Option<Broken> {
    let is_missing = parameter.place == Place::Query && parameter.description.is_empty();
    is_missing.then(|| Broken::NoDescription(parameter.name.clone()))
}

/// No tool has what is deprecated, and nobody hears of it: so a request has to be good without it.
fn needs_deprecated(operation: &Operation, schemas: &Schemas) -> Option<Broken> {
    let mut parameters = operation.parameters.iter();
    let parameter = parameters.find(|it| it.is_deprecated && it.required);
    let fields = match &operation.body {
        Body::Json(body) => schemas.fields(body).map(|fields| fields.all),
        Body::None | Body::Bytes => None,
    };
    let mut fields = fields.into_iter().flatten();
    let field = fields.find(|it| it.is_deprecated && it.is_required());
    let name = parameter.map(|it| it.name.clone());
    let name = name.or_else(|| field.map(|it| it.name));
    name.map(Broken::NeedsDeprecated)
}

/// A GET that asks for a role lists whoever has it, and gives nobody anything. Nor does a preview that says it only
/// reads: it shows what giving the role would do, and the sweep holds it to changing no row.
fn shares(operation: &Operation, schemas: &Schemas) -> Option<Broken> {
    let is_preview =
        operation.effect == Effect::Read && operation.id.as_str().starts_with("preview_");
    if operation.method == Method::Get || is_preview || operation.effect >= Effect::Share {
        return None;
    }
    let body = match &operation.body {
        Body::Json(body) => Some(body),
        Body::None | Body::Bytes => None,
    };
    let parameters = operation.parameters.iter().map(|it| match &it.value {
        Named::One(schema) | Named::List(schema) => schema,
    });
    let mut taken = body.into_iter().chain(parameters);
    let found = taken.find_map(|schema| {
        let mut reachable = schemas.reachable(schema).into_iter();
        reachable.find(|schema| SHARING.contains(&schema.name()))
    })?;
    Some(Broken::Shares(found.to_string()))
}

fn deletes(operation: &Operation) -> Option<Broken> {
    let deletes = operation.id.as_str().starts_with("delete_");
    (deletes && operation.effect != Effect::Destroy).then_some(Broken::Deletes)
}

/// Whoever reads the name knows how to read the answer.
fn lists(operation: &Operation) -> Option<Broken> {
    let is_list = matches!(operation.answer, Answer::Json(Shape::List { .. }));
    let says_so = operation.id.as_str().starts_with("list_");
    (says_so && !is_list).then_some(Broken::NoList)
}

/// The answers to a change of who can open something: of a whole list, and of one line in it. What they say is read
/// before the change is stored, and is left out for whoever has taken away their own access.
const ACCESS_CHANGED: [&str; 2] = ["AccessChanged", "LevelSet"];

/// Whoever takes away their own access gets no answer about the page any more, though the change was
/// made. So these routes answer with one of [`ACCESS_CHANGED`], which can say only that it was.
fn answers_after_share(operation: &Operation) -> Option<Broken> {
    let mut parts = operation.path.as_str().split('/');
    let changes = operation.effect != Effect::Read && parts.any(|part| part == "access");
    let is_kept = match &operation.answer {
        Answer::Nothing => true,
        Answer::Json(Shape::One(schema)) => ACCESS_CHANGED.contains(&schema.name()),
        Answer::Json(_)
        | Answer::Events(_)
        | Answer::Bytes(_)
        | Answer::Socket
        | Answer::Redirect => false,
    };
    (changes && !is_kept).then_some(Broken::AnswersAfterShare)
}

/// Whoever changes something hears what there is now, and need not ask for it. Only what is gone has nothing to say, and a
/// change of who has access: see [`answers_after_share`]. A route that no token may call is one of a screen of ours, which
/// asks for what it shows.
fn answers_a_change(operation: &Operation) -> Option<Broken> {
    let is_for_programs = match operation.token {
        TokenNeed::NotAsked | TokenNeed::Refused => false,
        TokenNeed::Read | TokenNeed::Write | TokenNeed::Full | TokenNeed::Admin => true,
    };
    let changes = match operation.effect {
        Effect::Add | Effect::Change | Effect::Share => true,
        Effect::Read | Effect::Destroy => false,
    };
    let is_about_access = operation.path.as_str().split('/').any(|it| it == "access");
    let is_asked = operation.is_built && is_for_programs && changes && !is_about_access;
    (is_asked && operation.answer == Answer::Nothing).then_some(Broken::AnswersNothing)
}

/// A token that only reads changes nothing. Whoever has full access shares and deletes for good, which a
/// token that only writes must not.
fn token_of_a_change(operation: &Operation) -> Option<Broken> {
    if operation.effect == Effect::Read {
        return None;
    }
    let is_full = operation.level == Some(Level::Full);
    match operation.token {
        TokenNeed::NotAsked | TokenNeed::Write => is_full.then_some(Broken::FullLevel),
        TokenNeed::Read if is_full => Some(Broken::FullLevel),
        TokenNeed::Read => Some(Broken::WriteToken),
        TokenNeed::Refused | TokenNeed::Full | TokenNeed::Admin => None,
    }
}

/// A token for one space never shares: it cannot see who else reads what it would share.
fn in_space(operation: &Operation) -> Option<Broken> {
    let takes_tokens = !matches!(operation.token, TokenNeed::NotAsked | TokenNeed::Refused);
    let fits = takes_tokens && operation.effect < Effect::Share;
    (operation.in_space && !fits).then_some(Broken::InSpace)
}

/// What a tool answers is read by a model, and kept by whoever runs it.
fn secret(operation: &Operation, schemas: &Schemas) -> Option<Broken> {
    let is_tool = match operation.tool {
        Exposure::Core | Exposure::Listed => true,
        Exposure::Off(_) => false,
    };
    let answer = answered(&operation.answer).filter(|_| is_tool)?;
    let secret = schemas.secret_in(answer)?;
    Some(Broken::Secret(secret.to_string()))
}

/// A link on another site leads to a GET, with the cookie of whoever follows it, and the answer is in their
/// browser. So what has a secret in its answer is asked for by another method: the rule for other sites holds
/// each of those by itself. It sees a secret only where the answer is JSON or events with a type for secrets in
/// it (`wire_secret!`): not one in a plain string, in bytes, in a header or in the place of a redirect.
fn secret_of_a_get(operation: &Operation, schemas: &Schemas) -> Option<Broken> {
    let answer = answered(&operation.answer).filter(|_| operation.method == Method::Get)?;
    let secret = schemas.secret_in(answer)?;
    Some(Broken::SecretOfGet(secret.to_string()))
}

fn answered(answer: &Answer) -> Option<&SchemaRef> {
    match answer {
        Answer::Json(shape) => Some(shape.schema()),
        Answer::Events(event) => Some(event),
        Answer::Nothing | Answer::Bytes(_) | Answer::Socket | Answer::Redirect => None,
    }
}

/// The rules for all routes together.
pub(crate) fn together(operations: &[Operation]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut ids = BTreeMap::new();
    let mut commands = BTreeMap::new();
    for operation in operations {
        let route = format!("{} {}", operation.method, operation.path);
        if let Some(first) = ids.insert(&operation.id, route.clone()) {
            problems.push(Problem::new(&route, Broken::SameId(first)));
        }
        let command = (&operation.group, &operation.verb);
        if let Some(first) = commands.insert(command, route.clone()) {
            problems.push(Problem::new(&route, Broken::SameCommand(first)));
        }
    }
    let core = operations.iter().filter(|it| it.tool == Exposure::Core);
    let core = core.count();
    if core > MAX_CORE {
        problems.push(Problem::new("the document", Broken::TooManyCore(core)));
    }
    problems
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
