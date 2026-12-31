//! Random people, answers that overlap with all else, and accidents, against a provider that is written down here in a few lines. Two things have to
//! hold whatever happens: nobody is ever let go whom the provider had not deactivated, but for a coincidence that nobody
//! can tell from it (`has_it_both_ways`), and whoever it did is let go
//! once it is well, if they had a session there or somebody else had signed in before them. Every other provider ends all that came of a
//! sign-in after some days.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, ensure};
use tokio::task::JoinSet;
use zettel_api::{PasswordSignIn, UserChange};
use zettel_db::sso::{Admit, Asking, SealedRefreshToken};

use super::Watched;
use crate::sso::support::{Chance, Claims, user};

const NAMES: [&str; 5] = ["Ben", "Cleo", "Dan", "Eve", "Finn"];
const STEPS: u32 = 70;
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// After this many seconds the provider takes a token no more.
const TOO_OLD: u64 = 2 * DAY;
/// A server asks once more only after a minute.
const AGAIN: u64 = MINUTE + 1;

fn one(chance: &mut Chance) -> &'static str {
    chance.pick(&NAMES)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    Well,
    /// A setting is wrong. The tokens stay good.
    RefusesEverybody,
    Away,
}

/// What it answers to a token.
enum Said {
    Known(SealedRefreshToken),
    Refused,
    Nothing,
}

struct Provider {
    health: Health,
    /// Whose each token is that was not used, when it was given, and when its person had signed in.
    tokens: BTreeMap<Vec<u8>, (&'static str, u64, u64)>,
    /// How long after a sign-in it ends all that came of it, if it does.
    grants_last: Option<u64>,
    /// How many seconds have gone by.
    now: u64,
    deactivated: BTreeSet<&'static str>,
    /// Who was deactivated since they last signed in, also if they no longer are.
    lost_all: BTreeSet<&'static str>,
    made: u64,
    /// Who has a session at the provider, and since when. It says when one is over. All that comes of it counts from there.
    sessions: BTreeMap<&'static str, u64>,
    /// When it last knew somebody, and when it last said that a session of theirs is over.
    known_at: BTreeMap<&'static str, u64>,
    said_at: BTreeMap<&'static str, u64>,
}

impl Provider {
    fn give(&mut self, name: &'static str, since: u64) -> SealedRefreshToken {
        self.made += 1;
        self.known_at.insert(name, self.now);
        let token = format!("token {}", self.made).into_bytes();
        self.tokens.insert(token.clone(), (name, self.now, since));
        SealedRefreshToken::new(token)
    }

    fn answer(&mut self, token: &SealedRefreshToken) -> Said {
        match self.health {
            Health::Away => Said::Nothing,
            Health::RefusesEverybody => Said::Refused,
            Health::Well => match self.tokens.remove(token.as_bytes()) {
                Some((name, given, since)) if self.takes(given, since) => {
                    Said::Known(self.give(name, since))
                }
                Some(_) | None => Said::Refused,
            },
        }
    }

    fn takes(&self, given: u64, since: u64) -> bool {
        let is_over = self
            .grants_last
            .is_some_and(|most| self.now - since >= most);
        self.now - given < TOO_OLD && !is_over
    }

    /// Whether it refuses somebody's token for a reason of its own in the very minutes in which they signed out. Then
    /// nobody can tell, and they have to sign in once more.
    fn has_it_both_ways(&self, name: &str) -> bool {
        let said = self.said_at.get(name).copied();
        let known = self.known_at.get(name).copied();
        said.is_some_and(|said| Some(said) >= known && self.now - said <= 12 * MINUTE)
    }

    fn end_tokens(&mut self, name: &'static str) {
        self.deactivated.insert(name);
        self.lost_all.insert(name);
        self.tokens.retain(|_, (whose, ..)| *whose != name);
    }
}

struct World {
    /// Nothing goes wrong, and the server is there all the time.
    is_calm: bool,
    people: Watched,
    provider: Provider,
    chance: Chance,
    sign_ins: u8,
    /// Questions that the provider has answered, while nobody has stored that yet.
    under_way: Vec<(Asking, Said)>,
    /// How many answers were stored, or got lost on the way there.
    stored: usize,
    /// When the tokens were kept that can be put back.
    kept_at: Option<u64>,
    /// How many answers there are for each that gets lost, if any does.
    accident_in: Option<u64>,
    suspended: BTreeSet<String>,
    /// Who has gone just now, and has to be out within minutes, whatever else happens.
    expected: BTreeSet<&'static str>,
    /// Whom an admin has enabled since they last signed in.
    trusted: BTreeSet<&'static str>,
    /// How often somebody was let go.
    let_go: usize,
    /// How often that was a mistake, because of what nobody can tell apart.
    mistaken: usize,
    /// How often somebody had to be let go, and was.
    known: usize,
    /// The same at the end, when the provider is well again.
    found: usize,
}

impl World {
    async fn new(seed: u64) -> Result<Self> {
        let is_calm = seed.is_multiple_of(3);
        let mut world = Self {
            is_calm,
            people: Watched::new(&NAMES).await?,
            provider: Provider {
                health: Health::Well,
                tokens: BTreeMap::new(),
                grants_last: seed.is_multiple_of(2).then_some(5 * DAY),
                now: 0,
                deactivated: BTreeSet::new(),
                lost_all: BTreeSet::new(),
                made: 0,
                sessions: BTreeMap::new(),
                known_at: BTreeMap::new(),
                said_at: BTreeMap::new(),
            },
            chance: Chance::new(seed),
            sign_ins: 0,
            under_way: Vec::new(),
            stored: 0,
            kept_at: None,
            accident_in: (!is_calm).then_some(400),
            suspended: BTreeSet::new(),
            expected: BTreeSet::new(),
            trusted: BTreeSet::new(),
            let_go: 0,
            mistaken: 0,
            known: 0,
            found: 0,
        };
        for name in NAMES {
            world.sign_in_with(name, true).await?;
        }
        world.people.db().watch_over_tokens().await?;
        Ok(world)
    }

    async fn passes(&mut self, seconds: u64) -> Result<()> {
        self.provider.now += seconds;
        self.people.passes(&format!("{seconds} seconds")).await?;
        if self.is_calm {
            // The server was there all the time, and only had nobody to ask about.
            let there = "UPDATE sso_watch SET seen_at = now()";
            self.people.server.test.run(there, &[]).await?;
        }
        Ok(())
    }

    async fn sign_in(&mut self, name: &'static str) -> Result<()> {
        // Now and then the browser leaves out the wish for a token.
        let has_token = self.chance.below(5) > 0;
        self.sign_in_with(name, has_token).await
    }

    async fn sign_in_with(&mut self, name: &'static str, has_token: bool) -> Result<()> {
        let can = self.provider.health == Health::Well && !self.provider.deactivated.contains(name);
        if !can || self.people.is_gone(name).await? {
            return Ok(());
        }
        let mut claims = Claims::of(name)?;
        let now = self.provider.now;
        let since = *self.provider.sessions.entry(name).or_insert(now);
        claims.logged_in_at = Some(SystemTime::now() - Duration::from_secs(now - since));
        // Whoever comes when its time is over has to log in there once more.
        if self
            .provider
            .grants_last
            .is_some_and(|most| now - since >= most)
        {
            self.provider.sessions.insert(name, now);
            claims.logged_in_at = Some(SystemTime::now());
        }
        if has_token {
            let since = self.provider.sessions[name];
            claims.refresh = Some(self.provider.give(name, since));
        }
        self.provider.lost_all.remove(name);
        self.trusted.remove(name);
        self.sign_ins = self.sign_ins.wrapping_add(1);
        let came = self
            .people
            .server
            .sign_in(&claims, Admit::Known, self.sign_ins);
        user(came.await?)?;
        Ok(())
    }

    async fn is_deactivated(&mut self, name: &'static str) -> Result<()> {
        let mut whose = self.provider.tokens.values().map(|(whose, ..)| *whose);
        let can_be_known = whose.any(|it| it == name) && self.provider.sessions.contains_key(name);
        if self.is_calm && can_be_known && !self.suspended.contains(name) {
            self.expected.insert(name);
        }
        self.provider.end_tokens(name);
        self.signs_out(name).await
    }

    /// Whoever has no session there any more signs out of nothing, and it says nothing.
    async fn signs_out(&mut self, name: &'static str) -> Result<()> {
        let is_away = self.provider.health == Health::Away;
        if self.provider.sessions.remove(name).is_none()
            || is_away
            || self.people.is_gone(name).await?
        {
            return Ok(());
        }
        self.provider.said_at.insert(name, self.provider.now);
        self.people.is_logged_out(name, Duration::ZERO).await
    }

    /// What it said about them once arrives again.
    async fn is_told_again(&mut self, name: &'static str) -> Result<()> {
        let Some(said) = self.provider.said_at.get(name) else {
            return Ok(());
        };
        let ago = Duration::from_secs(self.provider.now - said);
        if self.people.is_gone(name).await? {
            return Ok(());
        }
        self.people.is_logged_out(name, ago).await
    }

    /// One question. The provider answers it now, and what it says is stored now or later. It may get lost as well.
    async fn ask(&mut self, asking: Asking) -> Result<()> {
        let answer = self.provider.answer(asking.token());
        let is_slow = self.accident_in.is_some() && self.chance.below(4) == 0;
        if is_slow {
            self.under_way.push((asking, answer));
            return Ok(());
        }
        self.store(&asking, answer).await
    }

    /// What was under way is stored, in any order. Or a server is started anew, and it is lost.
    async fn answers_arrive(&mut self) -> Result<()> {
        while !self.under_way.is_empty() && self.chance.below(3) > 0 {
            let most = u64::try_from(self.under_way.len())?;
            let at = usize::try_from(self.chance.below(most))?;
            let (asking, answer) = self.under_way.swap_remove(at);
            self.store(&asking, answer).await?;
        }
        if self
            .accident_in
            .is_some_and(|most| self.chance.below(most) < 5)
        {
            self.under_way.clear();
        }
        Ok(())
    }

    async fn store(&mut self, asking: &Asking, answer: Said) -> Result<()> {
        self.stored += 1;
        let accident = self.accident_in.map(|most| self.chance.below(most));
        if accident == Some(0) {
            return Ok(());
        }
        let db = self.people.db();
        match answer {
            Said::Nothing => db.was_not_asked(asking).await?,
            Said::Known(_) | Said::Refused if accident == Some(1) => {
                db.got_no_answer(asking).await?
            }
            Said::Refused => drop(db.was_refused(asking).await?),
            Said::Known(next) => {
                let mut claims = Claims::of(self.people.name_of(asking)?)?;
                claims.refresh = Some(next);
                let said = claims.person();
                db.still_there(asking, &said, (None, None)).await?;
            }
        }
        Ok(())
    }

    /// Somebody keeps the tokens as they are now, or puts the ones back that were kept. A server is started on that, and
    /// can tell by the time that has passed, or by the timeline.
    async fn is_put_back(&mut self) -> Result<()> {
        let db = &self.people.server.test;
        if self.chance.below(2) == 0 {
            db.run("DROP TABLE IF EXISTS kept", &[]).await?;
            db.run("CREATE TABLE kept AS SELECT * FROM sso_refresh_tokens", &[])
                .await?;
            self.kept_at = Some(self.provider.now);
            return Ok(());
        }
        let kept_at = *self.kept_at.get_or_insert(self.provider.now);
        db.run(
            "CREATE TABLE IF NOT EXISTS kept AS SELECT * FROM sso_refresh_tokens",
            &[],
        )
        .await?;
        db.run("DELETE FROM sso_refresh_tokens", &[]).await?;
        let put_back = "INSERT INTO sso_refresh_tokens SELECT k.* FROM kept k
                          JOIN identities i ON i.issuer = k.issuer AND i.subject = k.subject";
        db.run(put_back, &[]).await?;
        // They have got older meanwhile.
        let ago = self.provider.now - kept_at;
        self.people.passes(&format!("{ago} seconds")).await?;
        db.run(
            if self.chance.below(2) == 0 {
                "UPDATE sso_watch SET seen_at = seen_at - interval '1 hour'"
            } else {
                "UPDATE sso_watch SET timeline = '00000000'"
            },
            &[],
        )
        .await?;
        Ok(())
    }

    /// A server asks about everybody whose turn it is.
    async fn round(&mut self) -> Result<()> {
        self.people.db().watch_over_tokens().await?;
        let before = self.stored;
        for _ in 0..40 {
            let Some(asking) = self.people.next().await? else {
                break;
            };
            self.ask(asking).await?;
        }
        self.answers_arrive().await?;
        // Nobody is let go but by an answer.
        if self.stored > before {
            self.check().await?;
        }
        Ok(())
    }

    /// Nobody is let go whom the provider has not deactivated.
    async fn check(&mut self) -> Result<()> {
        let now = self.people.suspended().await?;
        for name in now.difference(&self.suspended) {
            let is_gone = self.provider.lost_all.contains(name.as_str())
                && !self.trusted.contains(name.as_str());
            let nobody_can_tell = self.provider.has_it_both_ways(name);
            ensure!(
                is_gone || nobody_can_tell,
                "{name} was let go, and was not deactivated"
            );
            self.let_go += 1;
            self.mistaken += usize::from(!is_gone);
        }
        self.suspended = now;
        Ok(())
    }

    /// Whatever the provider says of them.
    async fn is_enabled_by_an_admin(&mut self, name: &'static str) -> Result<()> {
        if self.people.is_gone(name).await? {
            return Ok(());
        }
        let root = self
            .people
            .server
            .principal(&self.people.server.root)
            .await?;
        let root = root.instance_admin().context("an admin")?;
        let user = self.people.actor(name)?.id;
        let db = self.people.db();
        if self.suspended.remove(name) {
            db.change_user(&root, user, UserChange::Enable, PasswordSignIn::Everyone)
                .await?;
            self.trusted.insert(name);
        }
        Ok(())
    }

    async fn step(&mut self) -> Result<()> {
        let name = one(&mut self.chance);
        let what = self.chance.below(20);
        match if self.is_calm && (5..=13).contains(&what) {
            20
        } else {
            what
        } {
            0 | 15 => self.is_deactivated(name).await?,
            1..=2 => drop(self.provider.deactivated.remove(name)),
            3..=5 | 16..=17 => self.sign_in(name).await?,
            6 if self.chance.below(2) == 0 => self.provider.health = Health::RefusesEverybody,
            7 if self.chance.below(2) == 0 => self.provider.health = Health::Away,
            8..=9 | 12..=13 => self.provider.health = Health::Well,
            // It was set up anew.
            10 if self.chance.below(3) == 0 => {
                self.provider.tokens.clear();
                self.provider.sessions.clear();
            }
            11 if self.chance.below(4) == 0 => self.people.delete(name).await?,
            11 if self.chance.below(2) == 0 => self.is_put_back().await?,
            14 => self.is_enabled_by_an_admin(name).await?,
            18 => self.signs_out(name).await?,
            // The session has run out long ago, or what was said comes a second time.
            19 if self.chance.below(2) == 0 => drop(self.provider.sessions.remove(name)),
            19 => self.is_told_again(name).await?,
            _ => {}
        }
        if self.is_calm {
            return self.minutes_go_by().await;
        }
        // From a moment to days: the server may have been off meanwhile.
        let time = [
            5,
            MINUTE,
            6 * MINUTE,
            6 * MINUTE,
            46 * MINUTE,
            7 * HOUR,
            3 * DAY / 2,
        ];
        let at = usize::try_from(self.chance.below(7)).unwrap_or_default();
        self.passes(time[at]).await?;
        for _ in 0..self.chance.below(8) {
            self.round().await?;
            self.passes(AGAIN).await?;
        }
        self.round().await
    }

    /// Whoever has gone just now is out after these.
    async fn minutes_go_by(&mut self) -> Result<()> {
        for _ in 0..9 {
            self.passes(AGAIN).await?;
            self.round().await?;
        }
        for name in std::mem::take(&mut self.expected) {
            let is_out = self.suspended.contains(name);
            ensure!(is_out, "{name} was deactivated, and stays in");
            self.known += 1;
        }
        let quiet = self.chance.below(40) * MINUTE;
        self.passes(quiet).await?;
        self.round().await
    }

    /// Hours in which the server runs. Whoever can be let go has been let go after that.
    async fn a_day_goes_by(&mut self) -> Result<()> {
        for _ in 0..10 {
            self.passes(46 * MINUTE).await?;
            for _ in 0..3 {
                self.round().await?;
                self.passes(AGAIN).await?;
            }
        }
        Ok(())
    }

    async fn is_let_go(&mut self, name: &'static str) -> Result<()> {
        self.a_day_goes_by().await?;
        self.is_deactivated(name).await?;
        for _ in 0..7 {
            self.passes(AGAIN).await?;
            self.round().await?;
        }
        let is_out = self.suspended.contains(name);
        ensure!(is_out, "{name} has gone, and stays in");
        self.found += 1;
        Ok(())
    }

    /// The provider is well again, whatever happened before. The next one who goes is let go within minutes, by either of the
    /// two things that show it.
    async fn is_well(&mut self) -> Result<()> {
        self.provider.health = Health::Well;
        self.accident_in = None;
        for (asking, answer) in std::mem::take(&mut self.under_way) {
            self.store(&asking, answer).await?;
        }
        self.a_day_goes_by().await?;
        // Everybody who can logs in there anew, one after another, and has a token.
        self.provider.sessions.clear();
        let mut here = Vec::new();
        for name in NAMES {
            if !self.provider.deactivated.contains(name) && !self.people.is_gone(name).await? {
                self.sign_in_with(name, true).await?;
                here.push(name);
            }
        }
        // Whoever came first has a session there, which ends. So nobody else is needed for them.
        if let Some(first) = here.first().copied() {
            self.is_let_go(first).await?;
        }
        // Whoever came last has none any more, and somebody else came before them.
        if let [_, _, .., last] = here[..] {
            self.provider.sessions.remove(last);
            self.is_let_go(last).await?;
        }
        Ok(())
    }
}

/// What one world came to.
#[derive(Debug, Default)]
struct Came {
    let_go: usize,
    mistaken: usize,
    known: usize,
    found: usize,
}

async fn live(seed: u64) -> Result<Came> {
    let mut world = World::new(seed).await?;
    for step in 0..STEPS {
        world.step().await.with_context(|| format!("step {step}"))?;
    }
    // Before anybody is let go on purpose.
    let (let_go, mistaken) = (world.let_go, world.mistaken);
    world.is_well().await?;
    let came = Came {
        let_go,
        mistaken,
        known: world.known,
        found: world.found,
    };
    world.people.close().await?;
    Ok(came)
}

/// How many worlds there are, and how many of them at a time. Each has a database of its own, and asks it tens of thousands of
/// small questions, one after the other: one world waits for its answers most of the time.
const WORLDS: u64 = 24;
const AT_ONCE: usize = 6;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whoever_is_let_go_is_gone_and_whoever_is_gone_is_let_go() -> Result<()> {
    let mut all = Came::default();
    let mut living = JoinSet::new();
    let mut seeds = 0..WORLDS;
    loop {
        while living.len() < AT_ONCE
            && let Some(seed) = seeds.next()
        {
            living.spawn(async move { live(seed).await.with_context(|| format!("seed {seed}")) });
        }
        let Some(came) = living.join_next().await else {
            break;
        };
        let came = came??;
        all.let_go += came.let_go;
        all.mistaken += came.mistaken;
        all.known += came.known;
        all.found += came.found;
    }
    // Otherwise hardly anybody was gone, and this shows nothing.
    assert!(all.let_go > 30, "{all:?}");
    assert!(all.known > 20, "{all:?}");
    assert!(all.found > 30, "{all:?}");
    assert!(all.mistaken * 10 < all.let_go, "{all:?}");
    Ok(())
}
