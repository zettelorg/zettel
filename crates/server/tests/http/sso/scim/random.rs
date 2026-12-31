//! What a server makes of a provider that does what authentik does, for days: it goes through everything now and then,
//! says what changes in between, loses requests, is set up with a wrong filter and put right, and forgets what it knew.
//! An admin decides about whoever is shown, people sign in, and Ana has an account here with another address.
//!
//! In between, nobody loses a workspace that they are entitled to, unless the provider itself takes them out of the group.
//! Whoever is let go is out at once, unless too many are. Nobody is shown for a group that they have not left. At the end,
//! after one synchronisation that arrives, everybody at the provider has at least what the rules give, whoever is not
//! there is out or on the page, and nobody is locked out by a second account.
//!
//! What this server cannot know is written down here as well: somebody keeps what a group gave if the provider has never
//! said that they left it.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use tokio::runtime::Handle;
use tokio::task::JoinSet;
use zettel_api::{ScimHeldAccount, ScimWaitingFor};
use zettel_oidc_mock::Listing;

use super::super::rig::{Browser, landed, link, sign_in};
use super::HELD;
use super::days::{Days, GROUPS, NAMES, Somebody, Stands, Word};

const IS_CONNECTED: &str = "SELECT 'x' FROM identities WHERE user_id = $1::uuid";

impl Days {
    /// What the page says fits what the provider has said.
    async fn looks(&mut self) -> Result<()> {
        let shown = self.page().await?;
        ensure!(usize::try_from(shown.held_count)? == shown.held.len());
        for held in &shown.held {
            let person = self.who_has(&held.user_id.0.to_string()).await?;
            let name = &person.who.username;
            for group in &held.groups {
                self.seen.insert("held for a group");
                let has_left = self.has_said(&person.who, group, true).await?;
                ensure!(has_left, "{name} is shown for {group}, and has not left it");
            }
            let active = "SELECT 'x' FROM scim_people WHERE subject = $1 AND is_active";
            let is_active = self.is_true(active, &[&person.who.subject]).await?;
            let is_gone = held.account != ScimHeldAccount::Stays;
            ensure!(is_active != is_gone, "{name} is shown as gone, or not");
        }
        if !shown.silent.is_empty() {
            self.seen.insert("not sent");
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
        let shown = self.page().await?;
        let mut right = BTreeSet::new();
        for held in &shown.held {
            let person = self.who_has(&held.user_id.0.to_string()).await?;
            if held.account != ScimHeldAccount::Stays {
                right.insert(!person.may_come());
            }
            for group in &held.groups {
                right.insert(!person.is_there || !person.is_in(group));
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

    /// She connects her own account, or disconnects it again. If she has signed in to the one that the list made, an admin
    /// does what the guide says.
    async fn ana_moves(&mut self) -> Result<()> {
        let ana = self.people[0].clone();
        let own = self.it.rig.ana.id.0.to_string();
        let open = "SELECT 'x' FROM users u WHERE u.id = $1::uuid AND u.disabled_at IS NULL";
        if !ana.may_come() || !self.is_true(open, &[&own]).await? {
            return Ok(());
        }
        let hers = self.it.rig.ana.elsewhere(self.it.rig.db.pool()).await?;
        let mut browser = Browser::of(&hers);
        if self.is_true(IS_CONNECTED, &[&own]).await? {
            let answer = browser.delete(&self.it.rig.app, "/api/me/sign-in/oidc");
            let answer = answer.await?;
            ensure!(answer.status == 204, "{answer:?}");
            self.ana_left = true;
            return Ok(());
        }
        let second = "SELECT CASE WHEN last_used_at IS NOT NULL THEN 'used' ELSE 'unused' END FROM identities WHERE subject = $1";
        let second = self.it.rig.db.texts(second, &[&ana.who.subject]).await?;
        let second = second.into_iter().flatten().next();
        let answer = self.it.rig.go(&mut browser, link(), &ana.who).await?;
        let gone =
            "SELECT 'x' FROM scim_people WHERE subject = $1 AND NOT is_active AND NOT is_overruled";
        if self.is_true(gone, &[&ana.who.subject]).await? {
            // The provider has not said yet that she is there again.
            ensure!(landed(&answer)?.contains("account_disabled"), "{answer:?}");
            return Ok(());
        }
        if second.as_deref() == Some("used") {
            ensure!(landed(&answer)?.contains("already_linked"), "{answer:?}");
            self.seen.insert("helped");
            self.it.frees_the_connection().await?;
            self.it.rig.go(&mut browser, link(), &ana.who).await?;
            self.it.disables_the_second().await?;
        } else {
            ensure!(landed(&answer)? == "/connect", "{answer:?}");
        }
        self.seen.insert("connected");
        let answer = self.it.rig.say_yes(&mut browser).await?;
        ensure!(answer.status == 204, "{answer:?}");
        self.ana_left = false;
        Ok(())
    }

    /// Whoever is let go is out at once, unless three others were within the hour.
    async fn one_is_let_go(&mut self, at: usize, lost: Option<usize>) -> Result<()> {
        self.people[at].is_active = !self.people[at].is_active;
        let person = self.people[at].clone();
        let subject = &person.who.subject;
        let recent = "SELECT p.id::text FROM scim_people p WHERE p.subject <> $1 AND p.suspended_at > now() - interval '1 hour'";
        let others = self.it.rig.db.texts(recent, &[subject]).await?;
        // It may have said so before, and that they are back got lost.
        let waits = "SELECT 'x' FROM scim_people p WHERE p.subject = $1 AND NOT p.is_active AND (p.is_held OR p.is_overruled)";
        let waits = self.is_true(waits, &[subject]).await?;
        self.says(lost, Word::Changed(at)).await?;
        if lost.is_none() && !person.is_active && others.len() < 3 && !waits {
            let is_open = self
                .stands()
                .await?
                .get(subject)
                .is_some_and(|it| it.is_open);
            ensure!(!is_open, "{} is let go, and goes on", person.who.username);
        }
        Ok(())
    }

    /// Everybody but one leaves a group there within minutes, and one of those who are held for it is let go in the same hour.
    async fn many_leave(&mut self, group: &str) -> Result<()> {
        // Whoever has what a group gives has it by using the account.
        let here = "UPDATE identities SET last_used_at = now() WHERE last_used_at IS NULL AND NOT made_by_list
                       OR subject IN (SELECT subject FROM scim_people WHERE user_name <> 'ana')";
        self.it.rig.db.run(here, &[]).await?;
        self.says(None, Word::Everything(None)).await?;
        for at in 1..NAMES.len() - 1 {
            self.people[at].who.groups.retain(|it| it != group);
            self.says(None, Word::Moved(at, group)).await?;
        }
        let held = "SELECT p.user_name FROM scim_people p WHERE p.held_groups <> '{}' AND p.is_active AND p.user_name <> 'ana'";
        let held = self.it.rig.db.texts(held, &[]).await?;
        let mut held = held.into_iter().flatten();
        let one = held.find_map(|name| self.people.iter().position(|it| it.who.username == name));
        // For a group that gives nothing nobody is held, and nothing is used up.
        ensure!(
            group != "printers"
                || self
                    .page()
                    .await?
                    .held
                    .iter()
                    .all(|it| it.groups.iter().all(|it| it != group))
        );
        let at = one.unwrap_or(1);
        if self.people[at].may_come() {
            self.seen.insert(if group == "printers" {
                "let go after a group that gives nothing"
            } else if one.is_some() {
                "let go while held for a group"
            } else {
                "let go after a group"
            });
            self.one_is_let_go(at, None).await?;
        }
        Ok(())
    }

    async fn step(&mut self) -> Result<String> {
        let at = self.chance.below(NAMES.len());
        let group = self.chance.word(&GROUPS);
        let lost = self.chance.one_in(2).then_some(2);
        let what = self.chance.below(22);
        let name = self.people[at].who.username.clone();
        Ok(match what {
            0..=2 => {
                self.says(None, Word::Everything(None)).await?;
                "everything".to_owned()
            }
            3 => {
                self.says(Some(6), Word::Everything(None)).await?;
                "everything, with losses".to_owned()
            }
            4 => {
                let mut some = NAMES.to_vec();
                some.retain(|_| self.chance.one_in(2));
                let lost = self.chance.one_in(2).then_some(4);
                self.says(lost, Word::Everything(Some(&some))).await?;
                format!("a filter leaves {some:?}, lost {lost:?}")
            }
            5..=8 => {
                let groups = &mut self.people[at].who.groups;
                if groups.iter().any(|it| it == group) {
                    groups.retain(|it| it != group);
                } else {
                    groups.push(group.to_owned());
                }
                self.says(lost, Word::Moved(at, group)).await?;
                format!("{name} moves in or out of {group}, lost {lost:?}")
            }
            9..=11 if self.people[at].is_there => {
                self.one_is_let_go(at, lost).await?;
                format!("{name} is active or not, lost {lost:?}")
            }
            12 if at > 6 && self.people[at].is_there => {
                self.people[at].is_there = false;
                self.says(lost, Word::Deleted(at)).await?;
                format!("{name} is deleted, lost {lost:?}")
            }
            13 => {
                self.it.list = Listing::new();
                "it forgets all ids".to_owned()
            }
            14 | 15 if self.people[at].may_come() => {
                let who = self.people[at].who.clone();
                let mut browser = Browser::default();
                self.it.rig.go(&mut browser, sign_in("/"), &who).await?;
                format!("{name} signs in")
            }
            16 => {
                self.admin_decides().await?;
                "an admin decides".to_owned()
            }
            17 | 18 => {
                self.ana_moves().await?;
                "ana connects or disconnects".to_owned()
            }
            19 => {
                self.hours_go_by("1").await?;
                self.many_leave(group).await?;
                format!("many leave {group}")
            }
            20 => {
                self.hours_go_by("25").await?;
                "a day passes".to_owned()
            }
            _ => {
                self.hours_go_by("1").await?;
                "an hour passes".to_owned()
            }
        })
    }

    /// Whoever is in the group all the time keeps the same membership, unless the provider has taken them out in this very
    /// step or while they were suspended, or Ana has disconnected hers.
    async fn keeps(&self, before: &[Somebody], was: &BTreeMap<String, Stands>) -> Result<()> {
        let stands = self.stands().await?;
        for (person, now) in before.iter().zip(&self.people).skip(1) {
            let subject = &person.who.subject;
            for group in &GROUPS[..2] {
                let had = was.get(subject).and_then(|it| it.places.get(*group));
                let has = stands.get(subject).and_then(|it| it.places.get(*group));
                let mut all = [person, now].into_iter();
                let all_the_time = all.all(|it| it.is_there && it.is_in(group));
                if all_the_time && had.is_some() && had != has {
                    // What was said about somebody who was suspended counts once they are back.
                    let was_out = was.get(subject).is_some_and(|it| !it.is_open);
                    let is_said = self.has_said(&now.who, group, was_out).await?;
                    ensure!(is_said, "{} has lost {group}", person.who.username);
                }
            }
        }
        Ok(())
    }

    /// After days, and a synchronisation that has arrived as a whole.
    async fn is_in_step(&mut self) -> Result<()> {
        self.hours_go_by("25").await?;
        self.says(None, Word::Everything(None)).await?;
        self.settles().await?;
        let shown = self.page().await?;
        let stands = self.stands().await?;
        for person in self.people.clone() {
            let (subject, name) = (&person.who.subject, &person.who.username);
            let Some(has) = stands.get(subject) else {
                let waits = shown.waiting.iter().find(|it| it.user_name == *name);
                let is_known = waits.is_some_and(|it| it.why == ScimWaitingFor::Disconnected);
                ensure!(is_known || !person.may_come(), "{name} has no account");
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
            let mut silent = shown.silent.iter();
            let is_silent = silent.any(|it| it.user_id.0.to_string() == user);
            let is_gone = held.is_some_and(|it| it.account != ScimHeldAccount::Stays);
            if person.may_come() {
                ensure!(has.is_open, "{name} is locked out");
                ensure!(!is_gone && !is_silent, "{name} is said to be gone");
            } else if has.is_open {
                let kept = "SELECT 'x' FROM scim_people WHERE subject = $1 AND is_overruled";
                let is_kept = self.is_true(kept, &[subject]).await?;
                ensure!(
                    is_gone || is_silent || is_kept,
                    "{name} is gone, and nobody sees it"
                );
            }
            for group in &GROUPS[..2] {
                let is_in = person.is_there && person.is_in(group);
                let has_it = has.places.contains_key(*group);
                if person.may_come() && is_in {
                    ensure!(has_it, "{name} is in {group}, and has nothing of it");
                }
                if has.is_open
                    && has_it
                    && !is_in
                    && self.has_said(&person.who, group, true).await?
                {
                    let is_shown = held.is_some_and(|it| it.groups.iter().any(|it| it == group));
                    let kept = "SELECT 'x' FROM identities i JOIN scim_people p USING (issuer, subject)
                                 WHERE i.subject = $1 AND $2 = ANY(i.old_groups) AND NOT ($2 = ANY(p.held_groups))";
                    // An admin has let them keep it.
                    let is_kept = self.is_true(kept, &[subject, group]).await?;
                    ensure!(
                        is_shown || is_kept,
                        "{name} has left {group}, and nobody sees it"
                    );
                }
            }
        }
        self.nobody_is_locked_out().await
    }

    /// Ana's own account can always be connected, and is the only one of hers that is open then.
    async fn nobody_is_locked_out(&mut self) -> Result<()> {
        let own = self.it.rig.ana.id.0.to_string();
        if self.people[0].may_come() && !self.is_true(IS_CONNECTED, &[&own]).await? {
            self.ana_moves().await?;
            let is_connected = self.is_true(IS_CONNECTED, &[&own]).await?;
            ensure!(is_connected, "ana cannot connect her account");
            self.settles().await?;
        }
        let second =
            "SELECT 'x' FROM users u WHERE u.display_name = 'ana Example' AND u.disabled_at IS NULL
                         AND EXISTS (SELECT 1 FROM identities i WHERE i.user_id = $1::uuid)";
        ensure!(
            !self.is_true(second, &[&own]).await?,
            "ana has two accounts"
        );
        let left = "SELECT 'x' FROM memberships m JOIN sso_given_up g ON g.user_id = m.user_id";
        ensure!(
            !self.is_true(left, &[]).await?,
            "an empty account is still in a workspace"
        );
        Ok(())
    }
}

/// How many worlds there are, each with a server and a provider of its own, and how many of them live at the same time.
const WORLDS: u64 = 16;
const AT_ONCE: usize = 6;
const STEPS: u32 = 45;

/// One world. What has happened in it.
async fn world(seed: u64) -> Result<BTreeSet<&'static str>> {
    let mut days = Days::new(seed).await?;
    let mut log = Vec::new();
    let run = async {
        if seed.is_multiple_of(2) {
            // She was faster than the list, so it has never made an account for her.
            days.ana_moves().await?;
        }
        days.says(None, Word::Everything(None)).await?;
        days.settles().await?;
        for _ in 0..STEPS {
            let (before, was) = (days.people.clone(), days.stands().await?);
            days.another_step();
            log.push(days.step().await?);
            days.settles().await?;
            days.looks().await?;
            days.keeps(&before, &was).await?;
        }
        days.is_in_step().await
    };
    let done = Box::pin(run).await;
    done.with_context(|| format!("seed {seed}: {log:#?}"))?;
    days.it.close().await?;
    Ok(days.seen)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_provider_that_is_not_perfect_takes_nothing_from_the_wrong_people() -> Result<()> {
    let mut seeds = 0..WORLDS;
    let mut living = JoinSet::new();
    let mut seen = BTreeSet::new();
    loop {
        while living.len() < AT_ONCE
            && let Some(seed) = seeds.next()
        {
            // On a thread of its own: the compiler cannot tell that a world may go from one thread to another.
            let runtime = Handle::current();
            living.spawn_blocking(move || runtime.block_on(world(seed)));
        }
        let Some(done) = living.join_next().await else {
            break;
        };
        seen.append(&mut done??);
    }
    seen.remove("let go after a group");
    let all = [
        "apply",
        "connected",
        "held for a group",
        "helped",
        "keep",
        "let go after a group that gives nothing",
        "let go while held for a group",
        "not sent",
    ];
    assert_eq!(seen, BTreeSet::from(all));
    Ok(())
}
