//! Which secret key this database is sealed with, and storing a sealed thing once more. What is sealed is any bytes here:
//! only the server can open one.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{PageId, PublicLinkId};
use zettel_db::assistant::SealedKey;
use zettel_db::public::{KeptAddress, LinksOfPage, SealedAddress, StoredAddress};
use zettel_db::sso::{SealedRefreshToken, StoredToken, TokenWalk};
use zettel_db::{Db, Emptied, KeyId, KeyUse, Others, Scope, Walk};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, ISSUER};

use crate::public::{FOR_EVER, address_with};
use crate::support::{handle, world};
use crate::tree::support::Stage;

const OLDER: KeyId = KeyId::new([1; 32]);
const OLD: KeyId = KeyId::new([2; 32]);
const NEW: KeyId = KeyId::new([3; 32]);

async fn uses(db: &Db) -> Result<BTreeSet<(KeyId, &'static str)>> {
    let keys = db.secret_keys().await?.into_iter();
    let word = |is| match is {
        KeyUse::Present => "present",
        KeyUse::Before => "before",
        KeyUse::Missing => "missing",
        KeyUse::Over => "over",
    };
    Ok(keys.map(|(key, is)| (key, word(is))).collect())
}

#[tokio::test]
async fn a_key_is_from_before_until_nothing_is_left_under_it() -> Result<()> {
    let (test, _, db) = world().await?;
    let are = async |expected: &[(KeyId, &'static str)]| -> Result<()> {
        assert_eq!(uses(&db).await?, expected.iter().copied().collect());
        Ok(())
    };
    are(&[]).await?;
    db.use_secret_key(OLD, Others::Unnamed).await?;
    are(&[(OLD, "present")]).await?;
    // The next start with the same key writes nothing.
    let row = "SELECT xmin::text FROM secret_keys";
    let before = test.texts(row, &[]).await?;
    db.use_secret_key(OLD, Others::Unnamed).await?;
    assert_eq!(test.texts(row, &[]).await?, before);

    // Another key, and nobody has said anything about the one before it, until somebody does.
    db.use_secret_key(NEW, Others::Unnamed).await?;
    are(&[(OLD, "missing"), (NEW, "present")]).await?;
    db.use_secret_key(NEW, Others::Named(&[OLDER, OLD])).await?;
    are(&[(OLDER, "before"), (OLD, "before"), (NEW, "present")]).await?;

    // Whoever is not the server with the present key has no say.
    db.nothing_is_left_under(OLD, Emptied::All).await?;
    are(&[(OLDER, "before"), (OLD, "before"), (NEW, "present")]).await?;
    db.nothing_is_left_under(NEW, Emptied::These(&[OLD]))
        .await?;
    are(&[(OLDER, "before"), (OLD, "over"), (NEW, "present")]).await?;
    // It stays so at the next start, with the variable still there.
    db.use_secret_key(NEW, Others::Named(&[OLDER, OLD])).await?;
    db.nothing_is_left_under(NEW, Emptied::All).await?;
    are(&[(OLDER, "over"), (OLD, "over"), (NEW, "present")]).await?;

    // Back to the old one: what is sealed is under the new one now.
    db.use_secret_key(OLD, Others::Named(&[NEW])).await?;
    are(&[(OLDER, "over"), (OLD, "present"), (NEW, "before")]).await?;
    test.close().await
}

/// Many servers that start at the same moment, though one waits for the other: each finds the table as the one before left it.
#[tokio::test]
async fn whoever_says_it_at_the_same_time_says_the_same() -> Result<()> {
    let (test, _, db) = world().await?;
    db.use_secret_key(OLD, Others::Unnamed).await?;
    for (present, before) in [(NEW, OLD), (OLD, NEW), (NEW, OLD), (OLD, NEW)] {
        let others = [before];
        let start = || db.use_secret_key(present, Others::Named(&others));
        tokio::try_join!(start(), start(), start(), start())?;
        let expected = BTreeSet::from([(present, "present"), (before, "before")]);
        assert_eq!(uses(&db).await?, expected);
    }
    test.close().await
}

fn sealed_address(byte: u8) -> Result<SealedAddress> {
    SealedAddress::new(vec![byte; SealedAddress::BYTES]).context("another length")
}

async fn publish(db: &Db, owner: &Scope, page: PageId, byte: u8) -> Result<PublicLinkId> {
    let link = PublicLinkId::generate();
    let kept = KeptAddress::Sealed(sealed_address(byte)?);
    let (address, _) = address_with(owner, link, kept);
    db.create_public_link(owner, page, &FOR_EVER, &address)
        .await?;
    Ok(link)
}

async fn stored(db: &Db, link: PublicLinkId) -> Result<StoredAddress> {
    let mut walk = Walk::through_all();
    let part = db.inspect_link_addresses(&mut walk, 500).await?;
    let mut kept = part.context("no links")?.kept.into_iter();
    kept.find(|it| it.place.link == link).context("no link")
}

/// What was read is written over only where it still is.
#[tokio::test]
async fn an_address_is_stored_again_where_it_was_and_nowhere_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, page) = (&stage.db, &stage.owner, stage.pages.root);
    let (link, other) = (
        publish(db, owner, page, 1).await?,
        publish(db, owner, page, 1).await?,
    );
    let was = stored(db, link).await?;
    assert!(
        db.store_link_address_again(&was, &sealed_address(2)?)
            .await?
    );
    let now = stored(db, link).await?;
    assert_eq!(now.kept, KeptAddress::Sealed(sealed_address(2)?));
    assert_eq!(
        now.hash.as_bytes(),
        was.hash.as_bytes(),
        "visitors find it as before"
    );
    // Two servers at it: the second one has read what is there no more.
    assert!(
        !db.store_link_address_again(&was, &sealed_address(3)?)
            .await?
    );
    assert_eq!(stored(db, link).await?.kept, now.kept);
    let untouched = stored(db, other).await?;
    assert_eq!(untouched.kept, KeptAddress::Sealed(sealed_address(1)?));

    // Somebody has given it a new address meanwhile, or ended it.
    let kept = KeptAddress::Sealed(sealed_address(4)?);
    let (address, _) = address_with(owner, other, kept.clone());
    db.renew_public_link(owner, page, &address).await?;
    let late = sealed_address(5)?;
    assert!(!db.store_link_address_again(&untouched, &late).await?);
    assert_eq!(stored(db, other).await?.kept, kept);
    db.revoke_public_links(owner, page, LinksOfPage::All)
        .await?;
    assert!(
        !db.store_link_address_again(&now, &sealed_address(5)?)
            .await?
    );
    // One that is stored as it is is nobody's to seal.
    let secret = zettel_api::PublicLinkSecret::from_bytes(&[7; 32]);
    let plain = StoredAddress {
        kept: KeptAddress::Plain(secret),
        ..was
    };
    assert!(
        !db.store_link_address_again(&plain, &sealed_address(5)?)
            .await?
    );
    stage.close().await
}

#[tokio::test]
async fn a_key_of_a_provider_is_stored_again_for_the_address_that_it_was_for() -> Result<()> {
    let (test, world, db) = world().await?;
    AssistantWorld::create(&test, &world.a).await?;
    let seal = "UPDATE ai_connections SET key_sealed = decode(repeat('01', 60), 'hex')";
    test.run(seal, &[]).await?;
    let one = async || -> Result<_> { db.sealed_ai_keys().await?.pop().context("no key") };
    let was = one().await?;
    let new = SealedKey::new(vec![2; 60]);
    assert!(db.store_ai_key_again(&was, &new).await?);
    let now = one().await?;
    assert_eq!(now.key, new);
    assert!(!db.store_ai_key_again(&was, &new).await?, "a second time");
    // An admin moves the connection, and the key of the old address would go to the new one.
    let moved = "UPDATE ai_connections SET origin = 'https://other.example.org',
                                           address = 'https://other.example.org/v1'";
    test.run(moved, &[]).await?;
    assert!(
        !db.store_ai_key_again(&now, &SealedKey::new(vec![3; 60]))
            .await?
    );
    assert_eq!(one().await?.key, new);
    test.close().await
}

/// Three in each of the three tables, and one who waits and brought none.
const TOKENS: [&str; 3] = [
    "INSERT INTO identities (issuer, subject, user_id)
     SELECT $1, 'person ' || row_number() OVER (ORDER BY id), id FROM users ORDER BY id LIMIT 3",
    "INSERT INTO sso_refresh_tokens (issuer, subject, id, sealed)
     SELECT issuer, subject, gen_random_uuid(), convert_to('kept ' || subject, 'UTF8') FROM identities WHERE issuer = $1",
    "INSERT INTO sso_pending_links (id, secret_sha256, user_id, session_id, issuer, subject, auth_time, refresh_sealed, expires_at)
     SELECT gen_random_uuid(), sha256(convert_to(n::text, 'UTF8')), s.user_id, s.id, $1, 'waits ' || n, now(),
            CASE WHEN n < 4 THEN convert_to('waits ' || n, 'UTF8') END, now() + interval '10 minutes'
       FROM generate_series(1, 4) n, (SELECT id, user_id FROM sessions LIMIT 1) s",
];

const APP: &str = "INSERT INTO sso_app_sign_ins
        (id, secret_sha256, purpose, challenge, state, port, issuer, subject, groups, expires_at, refresh_sealed)
     SELECT gen_random_uuid(), sha256(convert_to('app ' || n, 'UTF8')), 'sign_in', sha256('c'), sha256('s'), 40000, $1,
            'comes ' || n, '{}', now() + interval '5 minutes', convert_to('comes ' || n, 'UTF8')
       FROM generate_series(1, 3) n";

async fn all_tokens(db: &Db) -> Result<Vec<StoredToken>> {
    let (mut walk, mut all) = (TokenWalk::default(), Vec::new());
    while let Some(part) = db.stored_refresh_tokens(&mut walk, 1).await? {
        assert!(part.len() <= 1);
        all.extend(part);
    }
    assert!(db.stored_refresh_tokens(&mut walk, 1).await?.is_none());
    Ok(all)
}

fn text(token: &StoredToken) -> Result<String> {
    Ok(String::from_utf8(token.token().as_bytes().to_vec())?)
}

/// Those that the app comes for are first, and then those that wait for a yes: that is the way that they go.
#[tokio::test]
async fn every_token_is_found_and_stored_again_wherever_it_is() -> Result<()> {
    let (test, _, db) = world().await?;
    for sql in TOKENS.into_iter().chain([APP]) {
        assert!(test.run(sql, &[ISSUER]).await? >= 3, "{sql}");
    }
    let all = all_tokens(&db).await?;
    let kinds = |tokens: &[StoredToken]| -> Result<Vec<String>> {
        let words = tokens.iter().map(text).collect::<Result<Vec<_>>>()?;
        Ok(words
            .iter()
            .filter_map(|word| Some(word.split(' ').next()?.to_owned()))
            .collect())
    };
    let expected = [["comes"; 3], ["waits"; 3], ["kept"; 3]].concat();
    assert_eq!(kinds(&all)?, expected);
    for token in &all {
        assert!(!format!("{token:?}").contains(token.subject()), "{token:?}");
        assert!(text(token)?.ends_with(token.subject()));
        let again = SealedRefreshToken::new(format!("again {}", text(token)?).into_bytes());
        assert!(db.store_token_again(token, &again).await?);
        assert!(!db.store_token_again(token, &again).await?, "twice");
    }
    let now = all_tokens(&db).await?;
    let now: BTreeSet<String> = now.iter().map(text).collect::<Result<_>>()?;
    let expected = all.iter().map(|it| Ok(format!("again {}", text(it)?)));
    assert_eq!(now, expected.collect::<Result<_>>()?);
    test.close().await
}

/// The handle of a program that only looks has all of it as well: `zettel verify` goes the same way.
#[tokio::test]
async fn whoever_only_looks_can_look_at_all_of_it() -> Result<()> {
    let test = TestDb::new().await?;
    handle(&test).use_secret_key(OLD, Others::Unnamed).await?;
    let db = zettel_db::connect_to_inspect(&test.url()).await?;
    assert_eq!(uses(&db).await?, BTreeSet::from([(OLD, "present")]));
    assert_eq!(all_tokens(&db).await?.len(), 0);
    assert!(db.use_secret_key(NEW, Others::Unnamed).await.is_err());
    db.close().await;
    test.close().await
}
