//! What authentik sends by itself about people and groups (SCIM 2.0), request by request. Written down from the source of
//! 2026.11: `lib/sync/outgoing/tasks.py`, `providers/scim/clients/{base,users,groups}.py`, `providers/scim/signals.py` and the
//! mappings that it comes with. Whoever calls it carries the requests to the server.
//!
//! What makes authentik hard to follow is here as well:
//!
//! - A complete synchronisation reads the whole list first, sends all people, then compares all groups, and at the end
//!   deletes whoever is not in its scope any more.
//! - It forgets which id somebody has here **before** it sends the deletion. If that gets lost, it never mentions them again.
//! - A request that gets lost is written into its log, and it goes on with the next one.
//! - A change at the provider is sent at once, and only for whoever is in its scope and known by an id.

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

/// What whoever carries the requests answers for one that did not get there.
pub const LOST: u16 = 0;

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

/// `None` for a request that was lost.
fn done(status: u16, answer: Value) -> Result<Option<Value>> {
    if status >= 400 {
        bail!("the server answered {status}: {answer}");
    }
    Ok((status != LOST).then_some(answer))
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

    /// A complete synchronisation. `people` are all there are, each with whether the account is active, and the groups are
    /// those that these are in and those that were sent before. Whoever was sent before and is not there any more is deleted.
    ///
    /// # Errors
    ///
    /// Fails if the server refuses something, or `send` fails.
    pub async fn synchronise(
        &mut self,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        self.synchronise_some(people, |_| true, send).await
    }

    /// The same if only those people `may` open the application. Whoever was sent before and may not is deleted at the end.
    /// Until then they are members of their groups, because it still knows them.
    ///
    /// # Errors
    ///
    /// As for [`Listing::synchronise`].
    pub async fn synchronise_some(
        &mut self,
        all: &[(Persona, bool)],
        may: impl Fn(&Persona) -> bool,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let people: Vec<_> = all.iter().filter(|(who, _)| may(who)).cloned().collect();
        let people = &people[..];
        let (status, config) = send(get("/ServiceProviderConfig")).await?;
        if let Some(config) = done(status, config)? {
            if config["patch"]["supported"] != json!(true) {
                bail!("a server without PATCH: {config}");
            }
            let most = config["bulk"]["maxOperations"].as_u64().unwrap_or_default();
            self.most = usize::try_from(most)?.max(1);
        }
        self.discover(people, send).await?;
        for (who, is_active) in people {
            self.write_person(who, *is_active, send).await?;
        }
        let named = people.iter().flat_map(|(who, _)| who.groups.clone());
        let names: BTreeSet<String> = named.chain(self.groups.keys().cloned()).collect();
        for name in names {
            self.write_group(&name, all, send).await?;
        }
        let is_there = |subject: &String| people.iter().any(|(who, _)| who.subject == *subject);
        let gone: Vec<String> = self
            .people
            .keys()
            .filter(|it| !is_there(it))
            .cloned()
            .collect();
        for subject in gone {
            self.delete(&subject, send).await?;
        }
        Ok(())
    }

    /// Reads all that is on the server's list. Whoever is there under a name or an address that somebody in the scope has,
    /// and whose id it does not know, is that one from then on.
    async fn discover(
        &mut self,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        for there in all_there("/Users", send).await? {
            self.adopt(&there, people)?;
        }
        for there in all_there("/Groups", send).await? {
            if let Some(name) = there["displayName"].as_str() {
                let id = id_of(&there)?;
                self.groups.entry(name.to_owned()).or_insert(id);
            }
        }
        Ok(())
    }

    fn adopt(&mut self, there: &Value, people: &[(Persona, bool)]) -> Result<()> {
        let id = id_of(there)?;
        if self.people.values().any(|known| *known == id) {
            return Ok(());
        }
        let is_it = |who: &Persona| {
            there["userName"] == json!(who.username)
                || there["emails"][0]["value"] == json!(who.email)
        };
        if let Some((who, _)) = people.iter().find(|(who, _)| is_it(who)) {
            self.people.insert(who.subject.clone(), id);
        }
        Ok(())
    }

    /// One account in the scope was changed or made. Its groups are not sent with it.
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
            self.people.remove(&who.subject);
        }
        let (status, answer) = send(post("/Users", body)).await?;
        let answer = if status == CONFLICT {
            Some(found("/Users", "userName", &who.username, send).await?)
        } else {
            done(status, answer)?
        };
        if let Some(answer) = answer {
            self.people.insert(who.subject.clone(), id_of(&answer)?);
        }
        Ok(())
    }

    async fn write_group(
        &mut self,
        name: &str,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        // It is what it was, so only its members are compared.
        if let Some(id) = self.groups.get(name).cloned() {
            if self.compare(&id, name, people, send).await? {
                return Ok(());
            }
            self.groups.remove(name);
        }
        let (status, answer) = send(post("/Groups", group(name))).await?;
        let answer = if status == CONFLICT {
            Some(found("/Groups", "displayName", name, send).await?)
        } else {
            done(status, answer)?
        };
        let Some(answer) = answer else {
            return Ok(());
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

    /// Reads the group at the server, and sends who is missing there and who is too much. `false` if there is none.
    async fn compare(
        &self,
        id: &str,
        name: &str,
        people: &[(Persona, bool)],
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<bool> {
        let (status, there) = send(get(&format!("/Groups/{id}"))).await?;
        if status == NOT_FOUND {
            return Ok(false);
        }
        let Some(there) = done(status, there)? else {
            return Ok(true);
        };
        let there = there["members"].as_array().cloned().unwrap_or_default();
        let there: BTreeSet<String> = there
            .iter()
            .filter_map(|member| member["value"].as_str().map(str::to_owned))
            .collect();
        let wanted = self.members(name, people);
        let new = wanted.difference(&there).map(|id| added(id));
        let gone = there.difference(&wanted).map(|id| removed(id));
        self.send_members(id, new.chain(gone).collect(), send)
            .await?;
        Ok(true)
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

    /// Somebody was put into a group or taken out of it there. That is sent if both were sent before.
    ///
    /// # Errors
    ///
    /// As for [`Listing::synchronise`].
    pub async fn move_person(
        &mut self,
        who: &Persona,
        name: &str,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let (Some(person), Some(group)) = (self.people.get(&who.subject), self.groups.get(name))
        else {
            return Ok(());
        };
        let is_in = who.groups.iter().any(|it| it == name);
        let step = if is_in {
            added(person)
        } else {
            removed(person)
        };
        self.send_members(&group.clone(), vec![step], send).await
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
        self.delete(&who.subject, send).await
    }

    /// Forgets who it is first, and says it then.
    async fn delete(
        &mut self,
        subject: &str,
        send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
    ) -> Result<()> {
        let Some(id) = self.people.remove(subject) else {
            return Ok(());
        };
        let (status, answer) = send(Outgoing {
            method: "DELETE",
            path: format!("/Users/{id}"),
            body: None,
        })
        .await?;
        if status != NOT_FOUND {
            done(status, answer)?;
        }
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

fn removed(id: &str) -> Value {
    json!({ "op": "remove", "path": format!("members[value eq \"{id}\"]") })
}

/// The whole list, page by page, up to the first request that is lost.
async fn all_there(
    path: &str,
    send: &mut impl AsyncFnMut(Outgoing) -> Result<(u16, Value)>,
) -> Result<Vec<Value>> {
    let mut all = Vec::new();
    loop {
        let start = all.len() + 1;
        let page = get(&format!("{path}?count=100&startIndex={start}"));
        let (status, page) = send(page).await?;
        let page = done(status, page)?.unwrap_or_default();
        let some = page["Resources"].as_array().cloned().unwrap_or_default();
        let is_last = some.is_empty();
        all.extend(some);
        if is_last || page["totalResults"] == json!(all.len()) {
            return Ok(all);
        }
    }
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
    let answer = done(status, answer)?.unwrap_or_default();
    let resources = answer["Resources"].as_array().cloned().unwrap_or_default();
    let is_it = |it: &&Value| {
        let name = it[attribute].as_str().unwrap_or_default();
        name.eq_ignore_ascii_case(value)
    };
    let found = resources.iter().find(is_it).cloned();
    found.context("it is said to be there, and is not found")
}
