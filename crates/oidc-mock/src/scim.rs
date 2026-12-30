//! What authentik sends by itself about people and groups (SCIM 2.0), request by request. Written down from the source of
//! 2026.11: `providers/scim/clients/{base,users,groups}.py` and the mappings that it comes with. Whoever calls it carries
//! the requests to the server.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use crate::Persona;

/// One request, under the address that an admin has entered.
#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    pub method: &'static str,
    /// With the query.
    pub path: String,
    pub body: Option<Value>,
}

/// The list as authentik keeps it: which id the server has given to whom.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    people: BTreeMap<String, String>,
    groups: BTreeMap<String, String>,
    /// `bulk.maxOperations` of the server.
    most: usize,
}

const NOT_FOUND: u16 = 404;
const CONFLICT: u16 = 409;

fn done(status: u16, answer: Value) -> Result<Value> {
    if status >= 400 {
        bail!("the server answered {status}: {answer}");
    }
    Ok(answer)
}

fn id_of(answer: &Value) -> Result<String> {
    let id = answer["id"].as_str().filter(|id| !id.is_empty());
    Ok(id.context("an answer without an id")?.to_owned())
}

/// As the default mapping makes it of an account.
fn person(who: &Persona, is_active: bool) -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
        "externalId": who.subject,
        "userName": who.username,
        "name": { "formatted": who.name, "givenName": who.name, "familyName": "" },
        "displayName": who.name,
        "active": is_active,
        "emails": [{ "value": who.email, "type": "other", "primary": true }],
    })
}

/// Without members: those are sent on their own to a server that knows `PATCH`.
fn group(name: &str) -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:Group"],
        "externalId": format!("group {name}"),
        "displayName": name,
    })
}

fn patch(operations: &[Value]) -> Value {
    json!({ "schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"], "Operations": operations })
}

impl Listing {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A full synchronisation: everybody, and then every group with who is in it. `people` are all there are, each with
    /// whether the account is active.
    ///
    /// # Errors
    ///
    /// Fails if the server refuses something, or `send` fails.
    pub async fn synchronise(
        &mut self,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let (status, config) = send(get("/ServiceProviderConfig")).await?;
        let config = done(status, config)?;
        if config["patch"]["supported"] != json!(true) {
            bail!("a server without PATCH: {config}");
        }
        let most = config["bulk"]["maxOperations"].as_u64().unwrap_or_default();
        self.most = usize::try_from(most)?.max(1);
        for (who, is_active) in people {
            self.write_person(who, *is_active, send).await?;
        }
        let named = people.iter().flat_map(|(who, _)| who.groups.clone());
        let names: BTreeSet<String> = named.chain(self.groups.keys().cloned()).collect();
        for name in names {
            self.write_group(&name, people, send).await?;
        }
        Ok(())
    }

    /// One account was changed. Its groups are not sent with it.
    ///
    /// # Errors
    ///
    /// As for [`Listing::synchronise`].
    pub async fn write_person(
        &mut self,
        who: &Persona,
        is_active: bool,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let body = person(who, is_active);
        if let Some(id) = self.people.get(&who.subject) {
            let mut body = body.clone();
            body["id"] = json!(id);
            let (status, answer) = send(put(format!("/Users/{id}"), body)).await?;
            if status != NOT_FOUND {
                done(status, answer)?;
                return Ok(());
            }
        }
        let (status, answer) = send(post("/Users", body)).await?;
        let answer = if status == CONFLICT {
            found("/Users", "userName", &who.username, send).await?
        } else {
            done(status, answer)?
        };
        self.people.insert(who.subject.clone(), id_of(&answer)?);
        Ok(())
    }

    async fn write_group(
        &mut self,
        name: &str,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        if let Some(id) = self.groups.get(name).cloned() {
            let whole = json!({ "op": "replace", "value": group(name) });
            let (status, answer) = send(patched(&id, &[whole])).await?;
            if status != NOT_FOUND {
                done(status, answer)?;
                return self.compare(&id, name, people, send).await;
            }
        }
        let (status, answer) = send(post("/Groups", group(name))).await?;
        let answer = if status == CONFLICT {
            found("/Groups", "displayName", name, send).await?
        } else {
            done(status, answer)?
        };
        let id = id_of(&answer)?;
        self.groups.insert(name.to_owned(), id.clone());
        let all = self.members(name, people);
        self.send_members(&id, all.iter().map(|id| added(id)).collect(), send)
            .await
    }

    /// The ids here of whoever is in the group. Somebody who has not been sent yet is left out.
    fn members(&self, name: &str, people: &[(Persona, bool)]) -> BTreeSet<String> {
        let members = people
            .iter()
            .filter(|(who, _)| who.groups.iter().any(|it| it == name));
        members
            .filter_map(|(who, _)| self.people.get(&who.subject).cloned())
            .collect()
    }

    /// Reads the group at the server, and sends who is missing there and who is too much.
    async fn compare(
        &self,
        id: &str,
        name: &str,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let (status, there) = send(get(&format!("/Groups/{id}"))).await?;
        let there = done(status, there)?;
        let there = there["members"].as_array().cloned().unwrap_or_default();
        let there: BTreeSet<String> = there
            .iter()
            .filter_map(|member| member["value"].as_str().map(str::to_owned))
            .collect();
        let wanted = self.members(name, people);
        let new = wanted.difference(&there).map(|id| added(id));
        let gone = there
            .difference(&wanted)
            .map(|id| json!({ "op": "remove", "path": format!("members[value eq \"{id}\"]") }));
        self.send_members(id, new.chain(gone).collect(), send).await
    }

    async fn send_members(
        &self,
        id: &str,
        operations: Vec<Value>,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        for some in operations.chunks(self.most.max(1)) {
            let (status, answer) = send(patched(id, some)).await?;
            done(status, answer)?;
        }
        Ok(())
    }

    /// The account was deleted.
    ///
    /// # Errors
    ///
    /// As for [`Listing::synchronise`].
    pub async fn delete_person(
        &mut self,
        who: &Persona,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let id = self
            .people
            .remove(&who.subject)
            .context("nobody was sent")?;
        let (status, answer) = send(Outgoing {
            method: "DELETE",
            path: format!("/Users/{id}"),
            body: None,
        })
        .await?;
        done(status, answer)?;
        Ok(())
    }
}

fn get(path: &str) -> Outgoing {
    Outgoing {
        method: "GET",
        path: path.to_owned(),
        body: None,
    }
}

fn post(path: &str, body: Value) -> Outgoing {
    Outgoing {
        method: "POST",
        path: path.to_owned(),
        body: Some(body),
    }
}

fn put(path: String, body: Value) -> Outgoing {
    Outgoing {
        method: "PUT",
        path,
        body: Some(body),
    }
}

fn patched(id: &str, operations: &[Value]) -> Outgoing {
    Outgoing {
        method: "PATCH",
        path: format!("/Groups/{id}"),
        body: Some(patch(operations)),
    }
}

fn added(id: &str) -> Value {
    json!({ "op": "add", "path": "members", "value": [{ "value": id }] })
}

/// The one of this name that the server says is there already.
async fn found(
    path: &str,
    attribute: &str,
    value: &str,
    send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
) -> Result<Value> {
    let filter = format!("{attribute} eq \"{value}\"")
        .replace(' ', "+")
        .replace('"', "%22");
    let (status, answer) = send(get(&format!("{path}?filter={filter}"))).await?;
    let answer = done(status, answer)?;
    let resources = answer["Resources"].as_array().cloned().unwrap_or_default();
    let is_it = |it: &&Value| {
        let name = it[attribute].as_str().unwrap_or_default();
        name.eq_ignore_ascii_case(value)
    };
    let found = resources.iter().find(is_it).cloned();
    found.context("it is said to be there, and is not found")
}
