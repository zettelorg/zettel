//! `PATCH`: what is to change of a person or a group (RFC 7644, 3.5.2). What a provider sends besides what this server
//! keeps is read over, as with the attributes of a whole resource, and so is a path that nobody here can read: whoever is
//! deactivated in the same request has to be out. Only what is about the attributes `active` and `members` and cannot be
//! understood is refused, because the provider has to hear that it did not happen.

use serde::Deserialize;
use serde_json::{Value, json};

use super::filter::Path;
use super::resource::{EmailIn, GroupIn, MemberIn, NameIn, PersonIn, Unusable, read, unusable};

/// As many as [`super::answer::config`] says.
pub(super) const MOST: usize = 1000;

const NOT_ONE: Unusable = unusable("invalidSyntax", "this is not a PATCH request of SCIM 2.0");
const NO_PATH: Unusable = unusable("invalidPath", "this server does not know such a path");
const NO_TARGET: Unusable = unusable("noTarget", "`remove` needs the path of what is to go");
const NO_VALUE: Unusable = unusable("invalidValue", "the value is not one for this path");
const TOO_MANY: Unusable = unusable("tooMany", "send at most 1000 operations in one request");

#[derive(Debug, Deserialize)]
struct Request {
    operations: Vec<Operation>,
}

#[derive(Debug, Deserialize)]
struct Operation {
    op: String,
    path: Option<String>,
    #[serde(default)]
    value: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verb {
    /// For all that is kept here, `add` and `replace` mean the same, but for the members of a group.
    Add,
    Replace,
    Remove,
}

fn operations(body: Value) -> Result<Vec<(Verb, Option<String>, Value)>, Unusable> {
    let request: Request = read(body).map_err(|_problem| NOT_ONE)?;
    if request.operations.len() > MOST {
        return Err(TOO_MANY);
    }
    let read = |Operation { op, path, value }: Operation| {
        let verb = match op.to_ascii_lowercase().as_str() {
            "add" => Verb::Add,
            "replace" => Verb::Replace,
            "remove" => Verb::Remove,
            _ => return Err(NOT_ONE),
        };
        Ok((verb, path, value))
    };
    request.operations.into_iter().map(read).collect()
}

/// `None` for a path to something that is not kept here. `important` is the attribute that must not be read over.
fn known(path: &str, important: &str) -> Result<Option<Path>, Unusable> {
    let read = Path::read(path);
    // Its name, up to what chooses one of several or leads to a part.
    let name = path.trim().split(['[', '.', ' ']).next();
    if read.is_none() && name.is_some_and(|name| name.eq_ignore_ascii_case(important)) {
        return Err(NO_PATH);
    }
    Ok(read)
}

/// One attribute as if it had come in a whole resource. `None` for a path that leads to nothing that is kept.
fn as_resource(path: &Path, value: Value) -> Option<Value> {
    let Path {
        attribute,
        chosen,
        part,
    } = path;
    match (attribute.as_str(), part.as_deref()) {
        ("emails", Some("value")) => {
            Some(json!({ "emails": [{ "value": value, "primary": true }] }))
        }
        // Any other part of an address, such as its type.
        ("emails", Some(_)) => None,
        ("emails", None) if chosen.is_some() => Some(json!({ "emails": [value] })),
        (attribute, None) => Some(json!({ attribute: value })),
        (attribute, Some(part)) => Some(json!({ attribute: { part: value } })),
    }
}

/// Later operations win.
pub(super) fn of_person(body: Value) -> Result<PersonIn, Unusable> {
    let mut changed = PersonIn::default();
    for (verb, path, value) in operations(body)? {
        // Nothing that is kept here can be taken away: a person without an address is one whose address does not change.
        if verb == Verb::Remove {
            continue;
        }
        let parts = match (path, value) {
            (Some(path), value) => vec![(path, value)],
            // Several attributes at once. Some providers write `name.givenName` here, or the long name of one.
            (None, Value::Object(fields)) => fields.into_iter().collect(),
            (None, _) => return Err(NO_VALUE),
        };
        for (path, value) in parts {
            let path = known(&path, "active")?;
            let part = path.and_then(|path| as_resource(&path, value));
            if let Some(part) = part {
                changed = with(changed, PersonIn::read(part)?);
            }
        }
    }
    Ok(changed)
}

/// What is said now, and what was said before it about everything else.
fn with(before: PersonIn, now: PersonIn) -> PersonIn {
    let emails = now.emails.filter(|all: &Vec<EmailIn>| !all.is_empty());
    PersonIn {
        externalid: now.externalid.or(before.externalid),
        username: now.username.or(before.username),
        displayname: now.displayname.or(before.displayname),
        name: match (now.name, before.name) {
            (Some(new), Some(old)) => Some(NameIn {
                formatted: new.formatted.or(old.formatted),
                givenname: new.givenname.or(old.givenname),
                familyname: new.familyname.or(old.familyname),
            }),
            (new, old) => new.or(old),
        },
        emails: emails.or(before.emails),
        active: now.active.or(before.active),
    }
}

/// One step for the members of a group, in the order in which they were sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Members {
    Add(Vec<String>),
    Remove(Vec<String>),
    /// These and nobody else.
    Are(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct GroupChange {
    pub(super) externalid: Option<String>,
    pub(super) displayname: Option<String>,
    pub(super) members: Vec<Members>,
}

fn ids(members: Vec<MemberIn>) -> Vec<String> {
    members.into_iter().map(|member| member.value).collect()
}

/// A list of members, or one alone.
fn members(value: Value) -> Result<Vec<String>, Unusable> {
    let value = if value.is_object() {
        json!([value])
    } else {
        value
    };
    read(value).map(ids).map_err(|_problem| NO_VALUE)
}

fn step(verb: Verb, path: &Path, value: Value) -> Result<Members, Unusable> {
    match (verb, &path.chosen) {
        (Verb::Remove, Some(filter)) if filter.attribute == "value" => {
            Ok(Members::Remove(vec![filter.value.clone()]))
        }
        (Verb::Remove, None) if value.is_null() => Ok(Members::Are(Vec::new())),
        (Verb::Remove, None) => members(value).map(Members::Remove),
        (Verb::Add, None) => members(value).map(Members::Add),
        (Verb::Replace, None) => members(value).map(Members::Are),
        (Verb::Add | Verb::Replace | Verb::Remove, Some(_)) => Err(NO_PATH),
    }
}

pub(super) fn of_group(body: Value) -> Result<GroupChange, Unusable> {
    let mut changed = GroupChange::default();
    for (verb, path, value) in operations(body)? {
        let path = match path {
            Some(path) => match known(&path, "members")? {
                Some(path) => Some(path),
                None => continue,
            },
            None => None,
        };
        let part = match path {
            Some(path) if path.attribute == "members" => {
                changed.members.push(step(verb, &path, value)?);
                continue;
            }
            None if verb == Verb::Remove => return Err(NO_TARGET),
            _ if verb == Verb::Remove => continue,
            Some(path) => as_resource(&path, value),
            None => Some(value),
        };
        let Some(part) = part else { continue };
        let GroupIn {
            externalid,
            displayname,
            members,
        } = read(part).map_err(|_problem| NO_VALUE)?;
        changed.externalid = externalid.or(changed.externalid);
        changed.displayname = displayname.or(changed.displayname);
        if let Some(members) = members {
            changed.members.push(match verb {
                Verb::Add => Members::Add(ids(members)),
                Verb::Replace | Verb::Remove => Members::Are(ids(members)),
            });
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(operations: Value) -> Value {
        json!({ "schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"], "Operations": operations })
    }

    /// The first two are of authentik, the others of other providers.
    #[test]
    fn members_come_and_go_in_the_order_that_was_sent() {
        let changed = of_group(patch(json!([
            { "op": "add", "path": "members", "value": [{ "value": "1" }] },
            { "op": "remove", "path": "members[value eq \"2\"]" },
            { "op": "Remove", "path": "members", "value": [{ "value": "3" }] },
            { "op": "Replace", "path": "members", "value": [] },
            { "op": "remove", "path": "members" },
            { "op": "add", "value": { "members": { "value": "4" } } },
        ])));
        // One member alone is only understood where the path says that it is one.
        assert_eq!(changed, Err(NO_VALUE));
        let changed = of_group(patch(json!([
            { "op": "add", "path": "members", "value": [{ "value": "1" }] },
            { "op": "remove", "path": "members[value eq \"2\"]" },
            { "op": "Remove", "path": "members", "value": [{ "value": "3" }] },
            { "op": "Replace", "path": "members", "value": [] },
            { "op": "remove", "path": "members" },
            { "op": "add", "value": { "members": [{ "value": "4" }] } },
        ])))
        .unwrap();
        let one = |id: &str| vec![id.to_owned()];
        assert_eq!(
            changed.members,
            [
                Members::Add(one("1")),
                Members::Remove(one("2")),
                Members::Remove(one("3")),
                Members::Are(Vec::new()),
                Members::Are(Vec::new()),
                Members::Add(one("4")),
            ]
        );
    }

    #[test]
    fn a_group_gets_another_name() {
        let value = json!({ "displayName": "cooks", "externalId": "g1", "schemas": [] });
        let changed = of_group(patch(json!([{ "op": "replace", "value": value }]))).unwrap();
        assert_eq!(changed.displayname.as_deref(), Some("cooks"));
        assert_eq!(changed.externalid.as_deref(), Some("g1"));
        assert_eq!(changed.members, []);
    }

    #[test]
    fn a_person_changes_in_every_way_that_providers_write_it() {
        let changed = of_person(patch(json!([
            { "op": "Replace", "path": "active", "value": "False" },
            { "op": "replace", "value": { "name.givenName": "Ana", "name.familyName": "Baker" } },
            { "op": "add", "path": "emails[type eq \"work\"].value", "value": "ana@example.org" },
            { "op": "replace", "path": "title", "value": "Cook" },
            { "op": "remove", "path": "displayName" },
        ])))
        .unwrap()
        .parts();
        assert_eq!(changed.is_active, Some(false));
        assert_eq!(changed.name.unwrap().as_str(), "Ana Baker");
        assert_eq!(changed.email.unwrap().as_str(), "ana@example.org");
        let changed = of_person(patch(
            json!([{ "op": "replace", "value": { "active": true } }]),
        ));
        assert_eq!(changed.unwrap().parts().is_active, Some(true));
    }

    /// Whatever else a provider sends about somebody in the same request, and whoever wrote its mapping.
    #[test]
    fn somebody_is_deactivated_whatever_else_is_in_the_request() {
        let gone = json!({ "op": "replace", "path": "active", "value": false });
        for other in [
            json!({ "op": "add", "path": "cost_center", "value": "12" }),
            json!({ "op": "add", "path": "urn:example:2.0:User:badge-no", "value": 7 }),
            json!({ "op": "add", "path": "urn:example:2.0:User:active", "value": true }),
            json!({ "op": "replace", "path": "addresses[type eq \"work\" and primary eq true].region", "value": "x" }),
            json!({ "op": "replace", "path": "a.b.c", "value": "x" }),
            json!({ "op": "replace", "path": "activeSince.at.all", "value": "x" }),
            json!({ "op": "replace", "path": "a b", "value": true }),
            json!({ "op": "replace", "path": "", "value": true }),
            json!({ "op": "remove", "path": "emails[type eq" }),
            json!({ "op": "remove" }),
            json!({ "op": "replace", "path": "emails", "value": 1 }),
            json!({ "op": "replace", "path": "name", "value": "Ana" }),
            json!({ "op": "replace", "path": "name.givenName", "value": ["Ana"] }),
            json!({ "op": "replace", "path": "displayName", "value": null }),
            json!({ "op": "replace", "value": { "emails": 1, "name.x.y": 2, "a b": 3, "userName": {} } }),
        ] {
            for all in [json!([gone, other]), json!([other, gone])] {
                let changed = of_person(patch(all)).unwrap().parts();
                assert_eq!(changed.is_active, Some(false), "{other}");
            }
        }
        let all =
            json!({ "emails": 1, "urn:ietf:params:scim:schemas:core:2.0:User:active": "False" });
        let changed = of_person(patch(json!([{ "op": "replace", "value": all }])));
        assert_eq!(changed.unwrap().parts().is_active, Some(false));
    }

    /// The same for a group. What is about its members and cannot be understood is refused, or nobody would ever know.
    #[test]
    fn members_go_whatever_else_is_in_the_request() {
        let gone = json!({ "op": "remove", "path": "members[value eq \"1\"]" });
        for other in [
            "cost_center",
            "urn:example:2.0:Group:x-y",
            "a b",
            "a.b.c",
            "",
        ] {
            let other = json!({ "op": "add", "path": other, "value": 1 });
            let changed = of_group(patch(json!([other, gone]))).unwrap();
            assert_eq!(changed.members, [Members::Remove(vec!["1".to_owned()])]);
        }
        for path in ["members[", "Members[value sw \"1\"]", "members.a.b"] {
            let other = json!({ "op": "remove", "path": path });
            assert_eq!(
                of_group(patch(json!([other, gone]))),
                Err(NO_PATH),
                "{path}"
            );
        }
    }

    #[test]
    fn what_is_no_patch_changes_nothing() {
        let op = |op: &str, path: &str, value: Value| {
            patch(json!([{ "op": op, "path": path, "value": value }]))
        };
        for (body, why) in [
            (json!({}), "invalidSyntax"),
            (op("move", "active", json!(true)), "invalidSyntax"),
            (op("replace", "active[x", json!(true)), "invalidPath"),
            (
                patch(json!([{ "op": "replace", "value": 1 }])),
                "invalidValue",
            ),
            (op("replace", "active", json!("perhaps")), "invalidValue"),
            (op("replace", "active.x", json!(false)), "invalidValue"),
        ] {
            let refused = of_person(body.clone()).map_err(|why| why.kind);
            assert_eq!(refused, Err(why), "{body}");
        }
        assert_eq!(of_group(patch(json!([{ "op": "remove" }]))), Err(NO_TARGET));
        assert_eq!(
            of_group(op("replace", "members[value eq \"1\"]", json!([]))),
            Err(NO_PATH)
        );
        let many = vec![json!({ "op": "remove", "path": "title" }); MOST + 1];
        assert_eq!(of_person(patch(json!(many))), Err(TOO_MANY));
    }
}
