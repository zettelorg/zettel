//! Random people, answers and accidents, against a provider that is written down here in a few lines. Two things have to
//! hold whatever happens: nobody is ever let go whom the provider had not deactivated, and whoever it did is let go
//! once it is well, if there is anybody else whom it knew before.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use zettel_db::sso::{Admit, Asking, SealedRefreshToken};

use super::Watched;
use crate::sso::support::{Claims, user};

const NAMES: [&str; 5] = ["Ben", "Cleo", "Dan", "Eve", "Finn"];
const STEPS: u32 = 70;
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// After this many seconds the provider takes a token no more.
const TOO_OLD: u64 = 2 * DAY;
/// A server asks once more only after a minute.
const AGAIN: u64 = MINUTE + 1;

/// The same numbers for the same seed (SplitMix64).
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (mixed ^ (mixed >> 31)) % most
    }

    fn one(&mut self) -> &'static str {
        let at = usize::try_from(self.below(5)).unwrap_or_default();
        NAMES[at]
    }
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
    /// Whose each token is that was not used, and when it was given.
    tokens: BTreeMap<Vec<u8>, (&'static str, u64)>,
    /// How many seconds have gone by.
    now: u64,
    deactivated: BTreeSet<&'static str>,
    /// Who was deactivated since they last signed in, also if they no longer are.
    lost_all: BTreeSet<&'static str>,
    made: u64,
}

impl Provider {
    fn give(&mut self, name: &'static str) -> SealedRefreshToken {
        self.made += 1;
        let token = format!("token {}", self.made).into_bytes();
        self.tokens.insert(token.clone(), (name, self.now));
        SealedRefreshToken::new(token)
    }

    fn answer(&mut self, token: &SealedRefreshToken) -> Said {
        match self.health {
            Health::Away => Said::Nothing,
            Health::RefusesEverybody => Said::Refused,
            Health::Well => match self.tokens.remove(token.as_bytes()) {
                Some((name, given)) if self.now - given < TOO_OLD => Said::Known(self.give(name)),
                Some(_) | None => Said::Refused,
            },
        }
    }

    fn deactivate(&mut self, name: &'static str) {
        self.deactivated.insert(name);
        self.lost_all.insert(name);
        self.tokens.retain(|_, (whose, _)| *whose != name);
    }
}

struct World {
    people: Watched,
    provider: Provider,
    chance: Chance,
    sign_ins: u8,
    /// How many answers there are for each that gets lost, if any does.
    accident_in: Option<u64>,
    suspended: BTreeSet<String>,
    /// How often somebody was let go.
    let_go: usize,
}

impl World {
    async fn new(seed: u64) -> Result<Self> {
        let mut world = Self {
            people: Watched::new(&NAMES).await?,
            provider: Provider {
                health: Health::Well,
                tokens: BTreeMap::new(),
                now: 0,
                deactivated: BTreeSet::new(),
                lost_all: BTreeSet::new(),
                made: 0,
            },
            chance: Chance(seed),
            sign_ins: 0,
            accident_in: Some(40),
            suspended: BTreeSet::new(),
            let_go: 0,
        };
        for name in NAMES {
            world.sign_in(name).await?;
        }
        Ok(world)
    }

    async fn passes(&mut self, seconds: u64) -> Result<()> {
        self.provider.now += seconds;
        self.people.passes(&format!("{seconds} seconds")).await
    }

    async fn sign_in(&mut self, name: &'static str) -> Result<()> {
        let can = self.provider.health == Health::Well && !self.provider.deactivated.contains(name);
        if !can || self.people.is_gone(name).await? {
            return Ok(());
        }
        let mut claims = Claims::of(name)?;
        claims.refresh = Some(self.provider.give(name));
        self.provider.lost_all.remove(name);
        self.sign_ins = self.sign_ins.wrapping_add(1);
        let came = self
            .people
            .server
            .sign_in(&claims, Admit::Known, self.sign_ins);
        user(came.await?)?;
        Ok(())
    }

    /// One question, whose answer now and then gets lost, or whose server dies before it is written down.
    async fn ask(&mut self, asking: &Asking) -> Result<()> {
        let answer = self.provider.answer(asking.token());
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

    /// A server asks about everybody whose turn it is.
    async fn round(&mut self) -> Result<()> {
        for _ in 0..40 {
            let Some(asking) = self.people.next().await? else {
                break;
            };
            self.ask(&asking).await?;
        }
        self.check().await
    }

    /// Nobody is let go whom the provider has not deactivated.
    async fn check(&mut self) -> Result<()> {
        let now = self.people.suspended().await?;
        for name in now.difference(&self.suspended) {
            let is_gone = self.provider.lost_all.contains(name.as_str());
            assert!(is_gone, "{name} was let go, and was not deactivated");
            self.let_go += 1;
        }
        self.suspended = now;
        Ok(())
    }

    async fn step(&mut self) -> Result<()> {
        let name = self.chance.one();
        match self.chance.below(20) {
            0 => self.provider.deactivate(name),
            1..=2 => drop(self.provider.deactivated.remove(name)),
            3..=5 => self.sign_in(name).await?,
            6 => self.provider.health = Health::RefusesEverybody,
            7 => self.provider.health = Health::Away,
            8..=9 | 12..=13 => self.provider.health = Health::Well,
            // It was set up anew.
            10 if self.chance.below(3) == 0 => self.provider.tokens.clear(),
            11 if self.chance.below(4) == 0 => self.people.delete(name).await?,
            _ => {}
        }
        // From a moment to days: the server may have been off meanwhile.
        let time = [5, MINUTE, 6 * MINUTE, 46 * MINUTE, 7 * HOUR, 3 * DAY / 2];
        let at = usize::try_from(self.chance.below(6)).unwrap_or_default();
        self.passes(time[at]).await?;
        for _ in 0..self.chance.below(3) {
            self.round().await?;
            self.passes(AGAIN).await?;
        }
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

    /// The provider is well. Whoever is gone, and can be known to be, is let go, and so is the next one who goes.
    async fn is_well(&mut self) -> Result<()> {
        self.provider.health = Health::Well;
        self.accident_in = None;
        self.a_day_goes_by().await?;
        let known = self.people.can_be_known_to_be_gone().await?;
        for name in &known {
            let is_out = self.suspended.contains(name);
            assert!(is_out, "{name} is gone, and stays in");
        }
        let mut here = Vec::new();
        for name in NAMES {
            self.sign_in(name).await?;
            if !self.provider.deactivated.contains(name) && !self.people.is_gone(name).await? {
                here.push(name);
            }
        }
        let [next, _, ..] = here[..] else {
            return Ok(());
        };
        self.a_day_goes_by().await?;
        self.provider.deactivate(next);
        self.a_day_goes_by().await?;
        assert!(
            self.suspended.contains(next),
            "{next} has gone, and stays in"
        );
        Ok(())
    }
}

#[tokio::test]
async fn whoever_is_let_go_is_gone_and_whoever_is_gone_is_let_go() -> Result<()> {
    let mut let_go = 0;
    for seed in 0..24 {
        let mut world = World::new(seed).await?;
        let lived = async {
            for step in 0..STEPS {
                world.step().await.with_context(|| format!("step {step}"))?;
            }
            world.is_well().await
        };
        lived.await.with_context(|| format!("seed {seed}"))?;
        let_go += world.let_go;
        world.people.close().await?;
    }
    // Otherwise hardly anybody was gone, and this shows nothing.
    assert!(let_go > 32, "{let_go}");
    Ok(())
}
