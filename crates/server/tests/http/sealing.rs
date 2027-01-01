//! Another `ZETTEL_SECRET_KEY`, with the one from before beside it: what opens meanwhile, what is sealed again and what
//! stays as it is. `crates/server/src/sealing.rs` says why. The journey `secret_key.rs` does it with a server that is killed.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use zettel_api::{CreatedPublicLink, PublicLinkId};
use zettel_db::Db;
use zettel_server::verify::{Disk, UnderAnOldKey, Verified, verify};
use zettel_server::{Config, SecretKey, SecretKeys, run_sealing, settle_secret_keys};

use crate::public::dialog::shown_again;
use crate::public::{Stage, links, secret_in};
use crate::support::App;
use crate::tenancy::send;

/// The key of these digits, after others.
fn keys(present: &str, before: &[&str]) -> Result<SecretKeys> {
    let key = |digits: &&str| SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32));
    let before = before.iter().map(key).collect::<Result<_>>()?;
    let keys = SecretKeys::from(key(&present)?).after(before);
    keys.context("the same key twice")
}

/// A page with links whose addresses are kept.
struct Kept {
    stage: Stage,
    db: Db,
    links: Vec<(PublicLinkId, String)>,
}

impl Kept {
    async fn new(by: &str, count: usize) -> Result<Self> {
        let stage = Stage::new().await?;
        let db = Db::from_pool(stage.db.pool().clone());
        let mut kept = Self {
            stage,
            db,
            links: Vec::new(),
        };
        kept.make(&Some(keys(by, &[])?), count).await?;
        Ok(kept)
    }

    fn app(&self, secret_key: Option<SecretKeys>) -> App {
        let config = Config {
            secret_key,
            ..Config::for_tests()
        };
        App::with_config(&self.stage.db, config)
    }

    async fn make(&mut self, secret_key: &Option<SecretKeys>, count: usize) -> Result<()> {
        let app = self.app(secret_key.clone());
        let a = &self.stage.world.a;
        let all = links(a, self.stage.pages.root, None);
        for _ in 0..count {
            let wish = json!({ "name": null, "shows": "page", "ends_at": null });
            let made = send(&app, &a.owner, Method::POST, &all, wish).await?;
            let made: CreatedPublicLink = made.json()?;
            let secret = secret_in(made.address.expose())?.to_owned();
            self.links.push((made.link.id, secret));
        }
        Ok(())
    }

    /// How many of the addresses a server with these keys shows, each of which has to be the right one.
    async fn shown_by(&self, secret_key: Option<SecretKeys>) -> Result<usize> {
        let app = self.app(secret_key);
        let a = &self.stage.world.a;
        let mut shown = 0;
        for (link, secret) in &self.links {
            let at = links(a, self.stage.pages.root, Some((*link, "/address/read")));
            let again = send(&app, &a.owner, Method::POST, &at, Value::Null).await?;
            if let Some(again) = shown_again(&again)? {
                ensure!(again == *secret, "another address");
                shown += 1;
            }
        }
        Ok(shown)
    }

    /// Every sealed address as it is in its row.
    async fn rows(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT id || ' ' || encode(address_sealed, 'hex') FROM public_links
                    WHERE address_sealed IS NOT NULL ORDER BY id";
        self.stage.db.texts(sql, &[]).await
    }

    /// Every key that the database knows is over, but for the present one.
    async fn is_settled(&self) -> Result<bool> {
        let left = "SELECT encode(id, 'hex') FROM secret_keys WHERE NOT is_present AND nothing_left_at IS NULL";
        Ok(self.stage.db.texts(left, &[]).await?.is_empty())
    }

    /// What a server does at its start, and in the background until it is done. Whether there was anything to look at.
    async fn starts(&self, secret_key: &SecretKeys) -> Result<bool> {
        let again = settle_secret_keys(&self.db, Some(secret_key)).await?;
        let has_work = again.is_some();
        if let Some(again) = again {
            run_sealing(self.db.clone(), again, CancellationToken::new()).await;
        }
        Ok(has_work)
    }

    async fn verified(&self, secret_key: &SecretKeys) -> Result<Verified> {
        Ok(verify(&self.db, None, Some(secret_key), |_news| {}).await?)
    }

    async fn close(self) -> Result<()> {
        self.stage.db.close().await
    }
}

#[tokio::test]
async fn another_key_opens_what_the_one_before_has_sealed_and_then_takes_its_place() -> Result<()> {
    let mut kept = Kept::new("ab", 3).await?;
    assert!(kept.starts(&keys("ab", &[])?).await?, "it is the first one");
    assert!(!kept.starts(&keys("ab", &[])?).await?, "nothing is new");
    let both = keys("cd", &["ab"])?;
    // Before anything is sealed again, and with something that is new.
    kept.make(&Some(both.clone()), 1).await?;
    assert_eq!(kept.shown_by(Some(both.clone())).await?, 4);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 1);
    let found = kept.verified(&both).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::Left(3));
    assert!(found.is_whole(), "{found:?}");

    let before = kept.rows().await?;
    assert!(kept.starts(&both).await?);
    let after = kept.rows().await?;
    let same = after.iter().filter(|row| before.contains(row)).count();
    assert_eq!((after.len(), same), (4, 1), "the new one stays as it is");
    assert_eq!(kept.shown_by(Some(both.clone())).await?, 4);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 4);
    assert_eq!(kept.shown_by(Some(keys("ab", &[])?)).await?, 0);
    let found = kept.verified(&both).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::CanGo);
    let alone = kept.verified(&keys("cd", &[])?).await?;
    assert_eq!(alone.under_an_old_key, UnderAnOldKey::NotAsked);

    // The next start looks once more as long as the old key is there, and writes nothing.
    for (next, looks) in [(both, true), (keys("cd", &[])?, false)] {
        assert_eq!(kept.starts(&next).await?, looks);
        assert_eq!(kept.rows().await?, after);
    }
    // And back again, as somebody does who regrets it.
    assert!(kept.starts(&keys("ab", &["cd"])?).await?);
    assert_eq!(kept.shown_by(Some(keys("ab", &[])?)).await?, 4);
    kept.close().await
}

/// Two keys ago, by somebody who was in a hurry. Which of the two sealed a thing nobody has to know.
#[tokio::test]
async fn there_can_be_several_keys_from_before() -> Result<()> {
    let mut kept = Kept::new("aa", 2).await?;
    kept.make(&Some(keys("ab", &[])?), 2).await?;
    let all = keys("cd", &["ab", "aa"])?;
    assert_eq!(kept.shown_by(Some(all.clone())).await?, 4);
    assert!(kept.starts(&all).await?);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 4);
    kept.close().await
}

async fn known(kept: &Kept) -> Result<usize> {
    let keys = "SELECT encode(id, 'hex') FROM secret_keys";
    Ok(kept.stage.db.texts(keys, &[]).await?.len())
}

/// It stops the start, says what to do, and changes nothing.
#[tokio::test]
async fn a_key_from_before_that_is_none_stops_the_start() -> Result<()> {
    let kept = Kept::new("ab", 2).await?;
    kept.starts(&keys("ab", &[])?).await?;
    let before = (kept.rows().await?, known(&kept).await?);
    for (wrong, words) in [
        (
            keys("cd", &["ee"])?,
            "opens nothing here: either this server has never had that key, or it has sealed nothing",
        ),
        (keys("cd", &["ee", "ef"])?, "the 1. of 2"),
    ] {
        let started = settle_secret_keys(&kept.db, Some(&wrong)).await;
        let error = started.err().context("it started")?.to_string();
        for words in [
            words,
            "sealed in this database, 2 open",
            "that ZETTEL_SECRET_KEY had until now",
            "If it is that key already, or if that one is lost, leave ZETTEL_SECRET_KEY_BEFORE out",
        ] {
            assert!(error.contains(words), "{error}");
        }
    }
    assert_eq!((kept.rows().await?, known(&kept).await?), before);
    assert_eq!(before.1, 1);

    // Beside the right one it does no harm, and is not taken for a key of this server later.
    let again = settle_secret_keys(&kept.db, Some(&keys("cd", &["ee", "ab"])?)).await?;
    assert!(again.is_some());
    assert_eq!(known(&kept).await?, 2);
    kept.close().await
}

/// With nothing sealed there is nothing that a key could open, so none is wrong.
#[tokio::test]
async fn no_key_from_before_is_wrong_where_nothing_is_closed() -> Result<()> {
    let kept = Kept::new("ab", 0).await?;
    assert!(kept.starts(&keys("ab", &["ee"])?).await? && kept.is_settled().await?);
    assert_eq!(known(&kept).await?, 1, "nobody knows whose it was");
    kept.close().await
}

/// Somebody has lost a key long ago. What it had sealed stays as it is, and keeps nothing else from being sealed again.
#[tokio::test]
async fn what_opens_with_no_key_is_left_as_it_is() -> Result<()> {
    let mut kept = Kept::new("ee", 1).await?;
    kept.make(&Some(keys("ab", &[])?), 2).await?;
    kept.starts(&keys("ab", &[])?).await?;
    let before = kept.rows().await?;
    // First without a word about the old key: nothing is lost by that, and nothing is over.
    for _ in 0..2 {
        assert!(kept.starts(&keys("cd", &[])?).await?);
        assert_eq!(kept.rows().await?, before);
        assert!(!kept.is_settled().await?);
    }
    let both = keys("cd", &["ab"])?;
    assert!(kept.starts(&both).await?);
    let after = kept.rows().await?;
    let same = after.iter().filter(|row| before.contains(row)).count();
    assert_eq!(same, 1);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 2);
    assert_eq!(kept.shown_by(Some(keys("ee", &[])?)).await?, 1);
    // The old key is over, and stops no later start although something does not open.
    assert!(kept.starts(&both).await? && kept.is_settled().await?);
    let found = kept.verified(&both).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::CanGo);
    assert_eq!(found.sealed_addresses.damaged(), 1);
    kept.close().await
}

/// The owner has decided it so: whoever sets a first key has asked for nothing about what is there.
#[tokio::test]
async fn a_first_key_leaves_plain_addresses_as_they_are() -> Result<()> {
    let mut kept = Kept::new("ab", 1).await?;
    kept.make(&None, 2).await?;
    let plain =
        "SELECT id || address_plain FROM public_links WHERE address_plain IS NOT NULL ORDER BY id";
    let before = kept.stage.db.texts(plain, &[]).await?;
    assert_eq!(before.len(), 2);
    assert!(settle_secret_keys(&kept.db, None).await?.is_none());
    kept.starts(&keys("ab", &[])?).await?;
    kept.starts(&keys("cd", &["ab"])?).await?;
    assert_eq!(kept.stage.db.texts(plain, &[]).await?, before);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 3);
    kept.close().await
}

/// From the first key to a second one, and then to a third with the first one still there from the time before. The second is
/// the one that everything is sealed with, so nothing may be taken for done.
#[tokio::test]
async fn a_key_that_was_forgotten_beside_an_older_one_stops_the_start() -> Result<()> {
    let kept = Kept::new("aa", 2).await?;
    kept.starts(&keys("aa", &[])?).await?;
    kept.starts(&keys("ab", &["aa"])?).await?;
    let before = kept.rows().await?;
    let forgotten = keys("cd", &["aa"])?;
    let error = settle_secret_keys(&kept.db, Some(&forgotten)).await.err();
    let error = error.context("it started")?.to_string();
    for words in [
        "lacks a key that this server has had",
        "2 open with no key",
        "Add the key that ZETTEL_SECRET_KEY had",
    ] {
        assert!(error.contains(words), "{error}");
    }
    assert_eq!(kept.rows().await?, before);
    let found = kept.verified(&forgotten).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::Unclear { closed: 2 });

    // It is lost: one start without any says so, and what it has sealed stays, whatever is changed later.
    kept.starts(&keys("cd", &[])?).await?;
    kept.starts(&forgotten).await?;
    assert_eq!(kept.rows().await?, before);
    let found = kept.verified(&forgotten).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::Unclear { closed: 2 });
    // It is found again.
    assert!(kept.starts(&keys("cd", &["aa", "ab"])?).await? && kept.is_settled().await?);
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 2);
    kept.close().await
}

/// `zettel verify` with a wrong key does not know that everything is done.
#[tokio::test]
async fn a_wrong_old_key_can_not_be_said_to_have_done_its_work() -> Result<()> {
    let kept = Kept::new("ab", 2).await?;
    let found = kept.verified(&keys("cd", &["ee"])?).await?;
    assert_eq!(found.under_an_old_key, UnderAnOldKey::Unclear { closed: 2 });
    kept.close().await
}

/// Nor does it blame a key when the disk does not say which ones there were.
#[tokio::test]
async fn no_key_is_blamed_for_a_disk_that_fails() -> Result<()> {
    let kept = Kept::new("ab", 2).await?;
    let both = keys("cd", &["ab"])?;
    kept.starts(&both).await?;
    kept.stage.db.break_block("secret_keys", 0).await?;
    for asked in [both, keys("ef", &["ab"])?] {
        let found = kept.verified(&asked).await?;
        assert_eq!(found.under_an_old_key, UnderAnOldKey::NotAsked);
        assert_eq!(found.disk, Disk::Failing);
    }
    kept.close().await
}

/// The server before had lost its lock and did not know it yet: it has sealed one more address after the new one had looked.
#[tokio::test]
async fn what_an_old_server_seals_too_late_is_found_at_the_next_start() -> Result<()> {
    let mut kept = Kept::new("ab", 1).await?;
    let both = keys("cd", &["ab"])?;
    kept.starts(&both).await?;
    kept.make(&Some(keys("ab", &[])?), 1).await?;
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 1);
    kept.starts(&both).await?;
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 2);
    kept.close().await
}

/// Neither stops the other, and each address is there afterwards.
#[tokio::test]
async fn two_servers_at_it_do_no_harm() -> Result<()> {
    let kept = Kept::new("ab", 12).await?;
    let both = keys("cd", &["ab"])?;
    tokio::try_join!(kept.starts(&both), async {
        let again = settle_secret_keys(&kept.db, Some(&both)).await?;
        if let Some(again) = again {
            run_sealing(kept.db.clone(), again, CancellationToken::new()).await;
        }
        anyhow::Ok(())
    })?;
    assert_eq!(kept.shown_by(Some(keys("cd", &[])?)).await?, 12);
    kept.close().await
}
