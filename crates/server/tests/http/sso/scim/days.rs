//! A provider that lives for days, a server that hears from it, and what both think of everybody.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use serde_json::Value;
use zettel_api::ScimAccess;
use zettel_oidc_mock::{LOST, Outgoing, Persona};

use super::Listed;
use crate::leaks::chance::Chance;

pub(super) const NAMES: [&str; 11] = [
    "ana", "ben", "cleo", "dan", "eve", "finn", "gil", "hana", "ida", "jo", "kim",
];
/// The first two give a workspace each, and the last one gives nothing.
pub(super) const GROUPS: [&str; 3] = ["family", "wiki", "printers"];

/// Somebody at the provider, as it is.
#[derive(Debug, Clone)]
pub(super) struct Somebody {
    pub(super) who: Persona,
    pub(super) is_active: bool,
    pub(super) is_there: bool,
}

impl Somebody {
    pub(super) fn may_come(&self) -> bool {
        self.is_there && self.is_active
    }

    pub(super) fn is_in(&self, group: &str) -> bool {
        self.who.groups.iter().any(|name| name == group)
    }
}

/// An account as it stands: whether it is open, and since when it is in which workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Stands {
    pub(super) is_open: bool,
    pub(super) places: BTreeMap<String, String>,
}

/// What the provider says.
pub(super) enum Word<'a> {
    /// All that it has, or only what a wrong filter leaves of it.
    Everything(Option<&'a [&'a str]>),
    Changed(usize),
    Moved(usize, &'a str),
    Deleted(usize),
}

/// Somebody on the list and a group on it, by their ids here.
type Place = (String, String);

pub(super) struct Days {
    pub(super) it: Listed,
    pub(super) chance: Chance,
    pub(super) people: Vec<Somebody>,
    /// Whom the provider has taken out of which group, and has not put back since. It says that also about somebody whom it
    /// does not know here any more, because a deletion got lost.
    said_left: BTreeSet<Place>,
    /// Those that it has said in this step.
    said_now: BTreeSet<Place>,
    /// What has happened at least once: a test in which nothing happens says nothing.
    pub(super) seen: BTreeSet<&'static str>,
    /// Ana has disconnected her account on purpose.
    pub(super) ana_left: bool,
}

/// Which steps for members a request has: whether somebody comes, and who.
fn steps(request: &Outgoing) -> Vec<(bool, Place)> {
    let Some(group) = request.path.strip_prefix("/Groups/") else {
        return Vec::new();
    };
    let steps = request.body.as_ref();
    let steps = steps.and_then(|body| body["Operations"].as_array());
    let read = |step: &Value| {
        let path = step["path"].as_str().unwrap_or_default();
        let comes = step["op"] == "add";
        let person = if comes {
            step["value"][0]["value"].as_str()
        } else {
            path.split('"').nth(1)
        };
        person.map(|person| (comes, (person.to_owned(), group.to_owned())))
    };
    steps.into_iter().flatten().filter_map(read).collect()
}

impl Days {
    pub(super) async fn new(seed: u64) -> Result<Self> {
        let it = Listed::new().await?;
        let mut chance = Chance::new(seed);
        let mut people = Vec::new();
        for name in NAMES {
            let mut who = Persona::new(name);
            for group in GROUPS {
                if !chance.one_in(3) {
                    who.groups.push(group.to_owned());
                }
            }
            it.rig.provider.welcome(who.clone());
            people.push(Somebody {
                who,
                is_active: true,
                is_there: true,
            });
        }
        Ok(Self {
            it,
            chance,
            people,
            said_left: BTreeSet::new(),
            said_now: BTreeSet::new(),
            seen: BTreeSet::new(),
            ana_left: false,
        })
    }

    /// The provider says something, and one request in so many is lost.
    pub(super) async fn says(&mut self, lost: Option<usize>, word: Word<'_>) -> Result<()> {
        let Self {
            it,
            chance,
            said_left,
            said_now,
            people,
            ..
        } = self;
        let (rig, secret, list) = (&it.rig, &it.secret, &mut it.list);
        let mut send = async |request: Outgoing| {
            if lost.is_some_and(|times| chance.one_in(times)) {
                return Ok((LOST, Value::Null));
            }
            for (comes, place) in steps(&request) {
                if comes {
                    said_left.remove(&place);
                    said_now.remove(&place);
                } else {
                    said_left.insert(place.clone());
                    said_now.insert(place);
                }
            }
            let is_change = request.body.is_some();
            let answer = super::send(rig, secret, request).await?;
            // The server does not wait for the end of it.
            if is_change && chance.one_in(4) {
                super::follow(rig).await?;
            }
            Ok(answer)
        };
        match word {
            Word::Everything(scope) => {
                let there = people.iter().filter(|it| it.is_there);
                let all: Vec<_> = there.map(|it| (it.who.clone(), it.is_active)).collect();
                let may =
                    |who: &Persona| scope.is_none_or(|some| some.contains(&who.username.as_str()));
                list.synchronise_some(&all, may, &mut send).await
            }
            Word::Changed(at) => {
                let person = &people[at];
                list.write_person(&person.who, person.is_active, &mut send)
                    .await
            }
            Word::Moved(at, group) => list.move_person(&people[at].who, group, &mut send).await,
            Word::Deleted(at) => list.delete_person(&people[at].who, &mut send).await,
        }
    }

    pub(super) fn another_step(&mut self) {
        self.said_now.clear();
    }

    /// Whether the provider has said that this person has left `group`, in this step alone or at any time, and nothing else
    /// since.
    pub(super) async fn has_said(&self, person: &Persona, group: &str, ever: bool) -> Result<bool> {
        let sql = "SELECT p.id || ' ' || g.id FROM scim_people p, scim_groups g WHERE p.subject = $1 AND g.name = $2";
        let place = self.it.rig.db.texts(sql, &[&person.subject, group]).await?;
        let said = if ever {
            &self.said_left
        } else {
            &self.said_now
        };
        let is_it = |place: &String| {
            place.split_once(' ').is_some_and(|(person, group)| {
                said.contains(&(person.to_owned(), group.to_owned()))
            })
        };
        Ok(place.iter().flatten().any(is_it))
    }

    pub(super) async fn hours_go_by(&self, hours: &str) -> Result<()> {
        let hours = format!("{hours} hours 1 minute");
        for sql in [
            "UPDATE scim_people SET sent_at = sent_at - $1::text::interval,
                                    suspended_at = suspended_at - $1::text::interval,
                                    lost_at = lost_at - $1::text::interval,
                                    held_groups_at = held_groups_at - $1::text::interval",
            "UPDATE identities SET groups_named_at = groups_named_at - $1::text::interval,
                                   groups_said_at = groups_said_at - $1::text::interval",
        ] {
            self.it.rig.db.run(sql, &[&hours]).await?;
        }
        Ok(())
    }

    /// What the server does all the time.
    pub(super) async fn settles(&self) -> Result<()> {
        self.it.follow().await?;
        self.it.rig.state.db().empty_given_up().await?;
        Ok(())
    }

    /// Of everybody whose account is connected, by their subject.
    pub(super) async fn stands(&self) -> Result<BTreeMap<String, Stands>> {
        let sql = "SELECT concat_ws('|', i.subject, CASE WHEN u.disabled_at IS NULL THEN 'open' ELSE 'shut' END, w.slug,
                                    m.joined_at)
                     FROM identities i JOIN users u ON u.id = i.user_id LEFT JOIN memberships m ON m.user_id = u.id
                     LEFT JOIN workspaces w ON w.id = m.workspace_id";
        let rows = self.it.rig.db.texts(sql, &[]).await?;
        let mut all: BTreeMap<String, Stands> = BTreeMap::new();
        for row in rows.into_iter().flatten() {
            let mut parts = row.split('|');
            let one = all
                .entry(parts.next().unwrap_or_default().to_owned())
                .or_default();
            one.is_open = parts.next() == Some("open");
            if let (Some(slug), Some(joined)) = (parts.next(), parts.next()) {
                one.places.insert(slug.to_owned(), joined.to_owned());
            }
        }
        Ok(all)
    }

    pub(super) async fn is_true(&self, sql: &'static str, values: &[&str]) -> Result<bool> {
        Ok(!self.it.rig.db.texts(sql, values).await?.is_empty())
    }

    /// Whoever at the provider has the account.
    pub(super) async fn who_has(&self, user: &str) -> Result<Somebody> {
        let sql = "SELECT subject FROM identities WHERE user_id = $1::uuid";
        let subject = self.it.rig.db.texts(sql, &[user]).await?.pop().flatten();
        let mut people = self.people.iter();
        let found = people.find(|it| Some(&it.who.subject) == subject.as_ref());
        anyhow::Context::context(found.cloned(), "nobody is connected")
    }

    pub(super) async fn page(&mut self) -> Result<ScimAccess> {
        self.it.access().await
    }
}
