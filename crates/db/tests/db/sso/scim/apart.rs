//! Accounts and groups are counted apart and held apart, and only what takes something from somebody counts.

use anyhow::Result;
use zettel_db::sso::{ScimGroupChange, ScimMembers, ScimPerson};
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, is_active, said};

const NAMES: [&str; 8] = ["Ana", "Ben", "Cleo", "Dan", "Eve", "Finn", "Gil", "Hana"];

async fn everybody(server: &Listed) -> Result<Vec<ScimPerson>> {
    let mut people = Vec::new();
    for name in NAMES {
        people.push(server.add(name).await?);
    }
    server.all_were_here().await?;
    Ok(people)
}

/// A group is emptied, and most of its people are held for that. One of them is let go at the provider meanwhile, and one
/// weeks later, when their own sign-ins have long said that they are in no such group: both are gone at once.
#[tokio::test]
async fn being_held_for_a_group_holds_no_suspension() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    server.follow().await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    assert_eq!(server.access().await?.held_count, 5);
    server.change(&people[7], &is_active(false)).await?;
    assert!(
        server
            .accounts()
            .await?
            .contains(&"Hana (suspended)".to_owned())
    );
    assert_eq!(server.access().await?.held_count, 4);

    let named = "UPDATE identities SET provider_groups = '{others}', old_groups = '{}', groups_named_at = now()";
    server.test.run(named, &[]).await?;
    assert_eq!(server.access().await?.held_count, 0);
    server.change(&people[6], &is_active(false)).await?;
    assert!(
        server
            .accounts()
            .await?
            .contains(&"Gil (suspended)".to_owned())
    );
    server.test.close().await
}

/// A group that is only for printers is emptied and another renamed, and somebody is let go within the same hour.
#[tokio::test]
async fn groups_that_give_nothing_use_nothing_up() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow guests=a:guest").await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    let printers = server.group("printers", &all).await?;
    let guests = server.group("guests", &all).await?;
    server.follow().await?;
    server
        .members(&printers, ScimMembers::Are(Vec::new()))
        .await?;
    let renamed = ScimGroupChange {
        name: Some("visitors".to_owned()),
        ..ScimGroupChange::default()
    };
    server
        .db
        .change_scim_group(&server.caller, guests.id, &renamed)
        .await?;
    assert_eq!(server.access().await?.held_count, 0);
    for person in &people[..3] {
        server.change(person, &is_active(false)).await?;
    }
    let gone = server.accounts().await?;
    assert_eq!(
        gone.iter()
            .filter(|name| name.contains("suspended"))
            .count(),
        3
    );

    // Those who wait for an account lose nothing either, and take nobody's place.
    let mut waiting = Vec::new();
    for name in ["Ida", "Jo", "Kim", "Lea"] {
        let mut change = said(name)?;
        change.email = None;
        waiting.push(server.db.add_scim_person(&server.caller, &change).await?);
    }
    let mut four: Vec<_> = waiting.iter().collect();
    four.push(&people[7]);
    let cooks = server.group("cooks", &four).await?;
    server.follow().await?;
    server
        .db
        .delete_scim_group(&server.caller, cooks.id)
        .await?;
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 0);
    assert!(!server.stands().await?.contains(&"a Hana member".to_owned()));
    server.test.close().await
}

/// Whoever has the secret invents people, to make room for suspending those who are real.
#[tokio::test]
async fn accounts_that_nobody_has_used_make_no_room() -> Result<()> {
    let server = Listed::new("").await?;
    let people = everybody(&server).await?;
    let mut invented = Vec::new();
    for n in 0..40 {
        invented.push(server.add(&format!("Nobody{n}")).await?);
    }
    for person in invented.iter().chain(&people) {
        server.change(person, &is_active(false)).await?;
    }
    let access = server.access().await?;
    let held: Vec<_> = access
        .held
        .iter()
        .map(|it| it.display_name.as_str())
        .collect();
    assert_eq!(held, NAMES[3..]);
    let went = "SELECT u.id::text FROM users u JOIN identities i ON i.user_id = u.id WHERE u.disabled_at IS NOT NULL
                   AND i.issuer = $1 AND i.last_used_at IS NULL";
    assert_eq!(server.test.texts(went, &[ISSUER]).await?.len(), 40);
    server.test.close().await
}

/// The provider names a group again from which somebody is held, or puts them back: nobody has to decide about them.
#[tokio::test]
async fn whoever_is_put_back_waits_no_more() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    server.follow().await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    server
        .members(&cooks, ScimMembers::Add(ids(&all[3..6])))
        .await?;
    let held = server.access().await?.held;
    let held: Vec<_> = held.iter().map(|it| it.display_name.as_str()).collect();
    assert_eq!(held, ["Gil", "Hana"]);
    let old = "SELECT u.display_name FROM users u JOIN identities i ON i.user_id = u.id WHERE i.old_groups <> '{}' ORDER BY 1";
    let old: Vec<_> = server
        .test
        .texts(old, &[])
        .await?
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(old, ["Gil", "Hana"]);
    server.test.close().await
}

/// The list was turned on this morning, everybody has an account, and hardly anybody has signed in. A group gets another
/// name at the provider. Nobody has anything to lose by that, so it holds nobody, and uses up nothing for somebody who has.
#[tokio::test]
async fn whoever_was_never_here_has_no_group_to_lose() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let mut people = Vec::new();
    for name in NAMES {
        people.push(server.add(name).await?);
    }
    let all: Vec<_> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    server.follow().await?;
    let here = "UPDATE identities SET last_used_at = now() WHERE subject = $1";
    server.test.run(here, &[&people[7].subject]).await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&all[..7])))
        .await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&all[7..])))
        .await?;
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 0);
    assert!(server.stands().await?.is_empty());
    server.test.close().await
}
