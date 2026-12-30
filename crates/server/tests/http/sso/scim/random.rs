//! What a server makes of a provider that does what authentik does, for days: it goes through everything now and then,
//! says what changes in between, loses requests, is set up with a wrong filter and put right, and forgets what it knew.
//! An admin decides about whoever is shown, people sign in, and one of them has an account here with another address.
//!
//! In between, nobody loses a workspace that they are entitled to all the time, and whoever is let go is out at once unless
//! too many are. At the end, after one synchronisation that arrives, everybody at the provider has at least what the rules
//! give, whoever is not there or not in a group has nothing of it unless an admin is shown that, and nobody is locked out
//! by a second account.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{ScimAccess, ScimGone, ScimWaitingFor};
use zettel_oidc_mock::{LOST, Listing, Outgoing, Persona};

use super::super::rig::{Browser, landed, link, sign_in};
use super::{HELD, Listed};
use crate::leaks::chance::Chance;

const NAMES: [&str; 11] = [
    "ana", "ben", "cleo", "dan", "eve", "finn", "gil", "hana", "ida", "jo", "kim",
];
/// The first two give a workspace each, and the last one gives nothing.
const GROUPS: [&str; 3] = ["family", "wiki", "printers"];

/// Somebody at the provider, as it is.
#[derive(Debug, Clone)]
struct Somebody {
    who: Persona,
    is_active: bool,
    is_there: bool,
}

impl Somebody {
    fn may_come(&self) -> bool {
        self.is_there && self.is_active
    }

    fn is_in(&self, group: &str) -> bool {
        self.who.groups.iter().any(|name| name == group)
    }
}

/// An account as it stands: whether it is open, and since when it is in which workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Stands {
    is_open: bool,
    places: BTreeMap<String, String>,
}

struct Days {
    it: Listed,
    chance: Chance,
    people: Vec<Somebody>,
    /// Ids on the list of whoever the provider has taken out of a group. It says that also about somebody whom it does not
    /// know here any more.
    taken_out: BTreeSet<String>,
    /// Which decisions were taken, and that somebody was shown for silence alone: a test in which nothing happens says nothing.
    seen: BTreeSet<&'static str>,
    /// She has disconnected her account on purpose.
    ana_left: bool,
}

/// What the provider says.
enum Word<'a> {
    /// All that it has, or only what a wrong filter leaves of it.
    Everything(Option<&'a [&'a str]>),
    Changed(usize),
    Moved(usize, &'a str),
    Deleted(usize),
}

impl Days {
    async fn new(seed: u64) -> Result<Self> {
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
            taken_out: BTreeSet::new(),
            seen: BTreeSet::new(),
            ana_left: false,
        })
    }

    /// The provider says something, and one request in so many is lost.
    async fn says(&mut self, lost: Option<usize>, word: Word<'_>) -> Result<()> {
        let Self {
            it,
            chance,
            taken_out,
            people,
            ..
        } = self;
        let (rig, secret, list) = (&it.rig, &it.secret, &mut it.list);
        let mut send = async |request: Outgoing| {
            if lost.is_some_and(|times| chance.one_in(times)) {
                return Ok((LOST, Value::Null));
            }
            let steps = request
                .body
                .as_ref()
                .and_then(|body| body["Operations"].as_array());
            for step in steps.into_iter().flatten() {
                let path = step["path"].as_str().unwrap_or_default();
                if step["op"] == "remove"
                    && let Some(id) = path.split('"').nth(1)
                {
                    taken_out.insert(id.to_owned());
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

    /// So long that nothing more comes for a synchronisation, and more may be suspended again.
    async fn time_passes(&self) -> Result<()> {
        for sql in [
            "UPDATE scim_access SET round_at = round_at - interval '61 minutes',
                                    settled_round_at = settled_round_at - interval '61 minutes'",
            "UPDATE scim_people SET sent_at = sent_at - interval '61 minutes', vouched_at = vouched_at - interval '61 minutes',
                                    suspended_at = suspended_at - interval '61 minutes',
                                    lost_at = lost_at - interval '61 minutes',
                                    held_groups_at = held_groups_at - interval '61 minutes'",
            "UPDATE scim_groups SET checked_at = checked_at - interval '61 minutes'",
            "UPDATE identities SET groups_named_at = groups_named_at - interval '61 minutes',
                                   groups_said_at = groups_said_at - interval '61 minutes'",
        ] {
            self.it.rig.db.run(sql, &[]).await?;
        }
        Ok(())
    }

    /// What the server does all the time.
    async fn settles(&self) -> Result<()> {
        self.it.follow().await?;
        let db = self.it.rig.state.db();
        db.empty_given_up().await?;
        db.settle_scim_round(self.it.rig.provider.issuer()).await?;
        self.it.follow().await
    }

    /// Of everybody whose account is connected, by their subject.
    async fn stands(&self) -> Result<BTreeMap<String, Stands>> {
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

    async fn is_true(&self, sql: &'static str, values: &[&str]) -> Result<bool> {
        Ok(!self.it.rig.db.texts(sql, values).await?.is_empty())
    }

    /// Whether the provider has, or would have, a reason to say that they are gone or have left `group`.
    fn is_right(&self, subject: &str, group: Option<&str>) -> bool {
        let found = self.people.iter().find(|it| it.who.subject == subject);
        found.is_none_or(|it| match group {
            None => !it.may_come(),
            Some(group) => !it.is_there || !it.is_in(group),
        })
    }

    /// The page says how many are shown, and shows them.
    async fn looks(&mut self) -> Result<()> {
        let shown = self.it.access().await?;
        ensure!(usize::try_from(shown.held_count)? == shown.held.len());
        if shown.held.iter().any(|it| it.gone == ScimGone::NotSent) {
            self.seen.insert("not sent");
        }
        if shown.held.iter().any(|it| !it.unsaid_groups.is_empty()) {
            self.seen.insert("unsaid");
        }
        if self.ana_left {
            let hers = "SELECT 'x' FROM identities WHERE subject = $1";
            let has_another = self.is_true(hers, &[&self.people[0].who.subject]).await?;
            ensure!(!has_another, "ana is given a second account");
        }
        Ok(())
    }

    /// An admin knows the people, and answers if the list is right about all who are shown, or wrong about all.
    async fn admin_decides(&mut self) -> Result<()> {
        let shown = self.it.access().await?;
        let mut right = BTreeSet::new();
        for held in &shown.held {
            let subject = self.subject_of(&held.user_id.0.to_string()).await?;
            if held.gone != ScimGone::No {
                right.insert(self.is_right(&subject, None));
            }
            for group in held.groups.iter().chain(&held.unsaid_groups) {
                right.insert(self.is_right(&subject, Some(group)));
            }
        }
        let decision = match right.into_iter().collect::<Vec<_>>()[..] {
            [true] => "apply",
            [false] => "keep",
            _ => return Ok(()),
        };
        self.seen.insert(decision);
        let answer = json!({ "decision": decision, "seen": shown.held_seen });
        let answer = self.it.root.post(&self.it.rig.app, HELD, answer).await?;
        ensure!(answer.status == 204, "{answer:?}: {shown:?}");
        Ok(())
    }

    async fn subject_of(&self, user: &str) -> Result<String> {
        let sql = "SELECT subject FROM identities WHERE user_id = $1::uuid";
        let subject = self.it.rig.db.texts(sql, &[user]).await?.pop().flatten();
        subject.context("nobody is connected")
    }

    /// Ana has an account here with a password and another address. She connects it, or disconnects it again.
    async fn ana_moves(&mut self) -> Result<()> {
        let ana = self.people[0].clone();
        let rig = &self.it.rig;
        let own = rig.ana.id.0.to_string();
        let sql = "SELECT 'x' FROM users u WHERE u.id = $1::uuid AND u.disabled_at IS NULL";
        if !ana.may_come() || !self.is_true(sql, &[&own]).await? {
            return Ok(());
        }
        let mut browser = Browser::of(&rig.ana.elsewhere(rig.db.pool()).await?);
        let connected = "SELECT 'x' FROM identities WHERE user_id = $1::uuid";
        if self.is_true(connected, &[&own]).await? {
            let answer = browser.delete(&rig.app, "/api/me/sign-in/oidc").await?;
            ensure!(answer.status == 204, "{answer:?}");
            self.ana_left = true;
            return Ok(());
        }
        // A list that has her as gone suspends the account that it made. Nobody takes that one over.
        let suspended = "SELECT 'x' FROM identities i JOIN users u ON u.id = i.user_id
                          WHERE i.subject = $1 AND u.disabled_at IS NOT NULL";
        let is_out = self.is_true(suspended, &[&ana.who.subject]).await?;
        let answer = rig.go(&mut browser, link(), &ana.who).await?;
        if is_out {
            ensure!(landed(&answer)?.contains("already_linked"), "{answer:?}");
            return Ok(());
        }
        ensure!(landed(&answer)? == "/connect", "{answer:?}");
        self.seen.insert("connected");
        let answer = rig.say_yes(&mut browser).await?;
        ensure!(answer.status == 204, "{answer:?}");
        self.ana_left = false;
        Ok(())
    }

    /// Whoever is let go is out at once, unless three others were within the hour.
    async fn one_is_let_go(&mut self, at: usize, lost: Option<usize>) -> Result<()> {
        self.people[at].is_active = !self.people[at].is_active;
        let person = self.people[at].clone();
        let recent = "SELECT p.id::text FROM scim_people p WHERE p.subject <> $1 AND p.suspended_at > now() - interval '1 hour'";
        let others = self.it.rig.db.texts(recent, &[&person.who.subject]).await?;
        let held =
            "SELECT 'x' FROM scim_people p WHERE p.subject = $1 AND (p.is_held OR p.is_overruled)";
        let waits = self.is_true(held, &[&person.who.subject]).await?;
        self.says(lost, Word::Changed(at)).await?;
        if lost.is_none() && !person.is_active && others.len() < 3 && !waits {
            let stands = self.stands().await?;
            let is_open = stands.get(&person.who.subject).is_some_and(|it| it.is_open);
            ensure!(!is_open, "{} is let go, and goes on", person.who.username);
        }
        Ok(())
    }

    async fn step(&mut self) -> Result<String> {
        let at = self.chance.below(NAMES.len());
        let group = self.chance.word(&GROUPS);
        let lost = self.chance.one_in(2).then_some(2);
        let what = self.chance.below(20);
        let name = self.people[at].who.username.clone();
        match what {
            0..=2 => {
                self.says(None, Word::Everything(None)).await?;
                if self.chance.one_in(2) {
                    self.time_passes().await?;
                }
            }
            3 => self.says(Some(6), Word::Everything(None)).await?,
            4 => {
                let mut some = NAMES.to_vec();
                some.retain(|_| self.chance.one_in(2));
                let lost = self.chance.one_in(2).then_some(4);
                self.says(lost, Word::Everything(Some(&some))).await?;
                return Ok(format!("a filter leaves {some:?}, lost {lost:?}"));
            }
            5..=8 => {
                let groups = &mut self.people[at].who.groups;
                if groups.iter().any(|it| it == group) {
                    groups.retain(|it| it != group);
                } else {
                    groups.push(group.to_owned());
                }
                self.says(lost, Word::Moved(at, group)).await?;
                return Ok(format!("{name} moves in or out of {group}, lost {lost:?}"));
            }
            9..=11 if self.people[at].is_there => {
                self.one_is_let_go(at, lost).await?;
                return Ok(format!("{name} is active or not, lost {lost:?}"));
            }
            12 if at > 6 && self.people[at].is_there => {
                self.people[at].is_there = false;
                self.says(lost, Word::Deleted(at)).await?;
                return Ok(format!("{name} is deleted, lost {lost:?}"));
            }
            13 => self.it.list = Listing::new(),
            14 | 15 if at > 0 && self.people[at].may_come() => {
                let who = self.people[at].who.clone();
                self.it
                    .rig
                    .go(&mut Browser::default(), sign_in("/"), &who)
                    .await?;
                return Ok(format!("{name} signs in"));
            }
            16 | 17 => self.admin_decides().await?,
            18 => self.ana_moves().await?,
            _ => self.time_passes().await?,
        }
        let kinds = [
            "everything",
            "everything",
            "everything",
            "everything with losses",
            "",
            "",
            "",
            "",
            "",
            "nothing",
            "nothing",
            "nothing",
            "nothing",
            "it forgets all ids",
            "nothing",
            "nothing",
            "an admin decides",
            "an admin decides",
            "ana connects or disconnects",
            "an hour passes",
        ];
        Ok(kinds[what].to_owned())
    }

    /// Whoever may come and is in the group all the time keeps the same membership, unless the provider has taken them out
    /// of one by its own words, or Ana has disconnected hers.
    async fn keeps(&self, before: &[Somebody], was: &BTreeMap<String, Stands>) -> Result<()> {
        let stands = self.stands().await?;
        let taken = "SELECT id::text FROM scim_people WHERE subject = $1";
        for (person, now) in before.iter().zip(&self.people).skip(1) {
            let subject = &person.who.subject;
            let ids = self.it.rig.db.texts(taken, &[subject]).await?;
            if ids.iter().flatten().any(|id| self.taken_out.contains(id)) {
                continue;
            }
            for group in &GROUPS[..2] {
                let had = was.get(subject).and_then(|it| it.places.get(*group));
                let has = stands.get(subject).and_then(|it| it.places.get(*group));
                let all_the_time = [person, now]
                    .iter()
                    .all(|it| it.is_there && it.is_in(group));
                if all_the_time && had.is_some() {
                    ensure!(had == has, "{} has lost {group}", person.who.username);
                }
            }
        }
        Ok(())
    }

    /// After a synchronisation that has arrived as a whole.
    async fn is_in_step(&mut self) -> Result<()> {
        self.says(None, Word::Everything(None)).await?;
        self.time_passes().await?;
        self.settles().await?;
        let shown = self.it.access().await?;
        let stands = self.stands().await?;
        for person in self.people.clone() {
            let (subject, name) = (&person.who.subject, &person.who.username);
            let waits = shown.waiting.iter().find(|it| it.user_name == *name);
            let Some(has) = stands.get(subject) else {
                let why = waits.map(|it| it.why);
                let is_known = why == Some(ScimWaitingFor::Disconnected) && name == "ana";
                ensure!(
                    is_known || !person.may_come(),
                    "{name} has no account: {why:?}"
                );
                continue;
            };
            let user = "SELECT user_id::text FROM identities WHERE subject = $1";
            let user = self
                .it
                .rig
                .db
                .texts(user, &[subject])
                .await?
                .pop()
                .flatten();
            let user = user.context("no account")?;
            let held = shown
                .held
                .iter()
                .find(|it| it.user_id.0.to_string() == user);
            let vouched = "SELECT 'x' FROM scim_people WHERE subject = $1 AND (is_overruled OR vouched_at >= sent_at)";
            if person.may_come() {
                ensure!(has.is_open, "{name} is locked out");
                ensure!(
                    held.is_none_or(|it| it.gone == ScimGone::No),
                    "{name} is said to be gone"
                );
            } else if has.is_open && !self.is_true(vouched, &[subject]).await? {
                ensure!(
                    held.is_some_and(|it| it.gone != ScimGone::No),
                    "{name} is gone, and nobody sees it"
                );
            }
            for group in &GROUPS[..2] {
                let is_in = person.is_there && person.is_in(group);
                let has_it = has.places.contains_key(*group);
                if person.may_come() && is_in {
                    ensure!(has_it, "{name} is in {group}, and has nothing of it");
                }
                let vouched =
                    "SELECT 'x' FROM scim_people WHERE subject = $1 AND $2 = ANY(vouched_groups)";
                if has.is_open
                    && has_it
                    && !is_in
                    && !self.is_true(vouched, &[subject, group]).await?
                {
                    let is_shown = held.is_some_and(|it| {
                        it.gone != ScimGone::No
                            || it
                                .groups
                                .iter()
                                .chain(&it.unsaid_groups)
                                .any(|name| name == group)
                    });
                    ensure!(is_shown, "{name} has left {group}, and nobody sees it");
                }
            }
        }
        self.nobody_is_locked_out(&shown).await
    }

    /// Ana's own account can always be connected, and is the only one of hers that is open then.
    async fn nobody_is_locked_out(&mut self, _shown: &ScimAccess) -> Result<()> {
        let own = self.it.rig.ana.id.0.to_string();
        let connected = "SELECT 'x' FROM identities WHERE user_id = $1::uuid";
        if self.people[0].may_come() && !self.is_true(connected, &[&own]).await? {
            self.ana_moves().await?;
            ensure!(
                self.is_true(connected, &[&own]).await?,
                "ana cannot connect her account"
            );
            self.settles().await?;
        }
        let second =
            "SELECT 'x' FROM users u WHERE u.display_name = 'ana Example' AND u.disabled_at IS NULL
                         AND EXISTS (SELECT 1 FROM identities i WHERE i.user_id = $1::uuid)";
        ensure!(
            !self.is_true(second, &[&own]).await?,
            "ana has two accounts"
        );
        let empty = "SELECT 'x' FROM users u JOIN memberships m ON m.user_id = u.id JOIN sso_given_up g ON g.user_id = u.id";
        ensure!(
            !self.is_true(empty, &[]).await?,
            "an empty account is still in a workspace"
        );
        Ok(())
    }
}

#[tokio::test]
async fn a_provider_that_is_not_perfect_takes_nothing_from_the_wrong_people() -> Result<()> {
    let (seeds, steps) = (0..16, 45);
    let mut seen = BTreeSet::new();
    for seed in seeds {
        let mut days = Days::new(seed).await?;
        let mut log = Vec::new();
        let run = async {
            if seed % 2 == 0 {
                // She was faster than the list, so it has never made an account for her.
                days.ana_moves().await?;
            }
            days.says(None, Word::Everything(None)).await?;
            days.settles().await?;
            for _ in 0..steps {
                let (before, was) = (days.people.clone(), days.stands().await?);
                log.push(days.step().await?);
                days.settles().await?;
                days.looks().await?;
                days.keeps(&before, &was).await?;
            }
            days.is_in_step().await
        };
        let done = Box::pin(run).await;
        done.with_context(|| format!("seed {seed}: {log:#?}"))?;
        seen.append(&mut days.seen);
        days.it.close().await?;
    }
    let all = ["apply", "connected", "keep", "not sent", "unsaid"];
    assert_eq!(seen, BTreeSet::from(all));
    Ok(())
}
