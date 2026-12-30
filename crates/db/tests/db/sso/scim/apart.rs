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

/// The rule for a group of a workspace is about another group of the provider now, and the places in it still say the one
/// from before. If that other group is emptied, it takes the places of a few, and an admin decides about the rest.
#[tokio::test]
async fn a_place_is_kept_by_the_rule_of_now() -> Result<()> {
    let mut server = Listed::new("everybody=a:member").await?;
    server.friends_are(&["cooks"]).await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    server.group("everybody", &all).await?;
    server.group("cooks", &all).await?;
    let bakers = server.group("bakers", &all).await?;
    server.follow().await?;
    assert_eq!(server.friends().await?, 8);
    server.friends_are(&["bakers"]).await?;
    server
        .members(&bakers, ScimMembers::Are(Vec::new()))
        .await?;
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 5);
    assert_eq!(server.friends().await?, 5);
    server.test.close().await
}

/// The same workspace, role and group by two groups of the provider. Leaving one of them takes nothing, so it holds nobody
/// and uses up nothing for whoever leaves the other one.
#[tokio::test]
async fn a_group_that_another_one_makes_up_for_takes_nothing() -> Result<()> {
    let mut server =
        Listed::new("cooks=a:member:follow bakers=a:admin:follow guests=b:guest:follow").await?;
    server.friends_are(&["cooks", "bakers"]).await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    let bakers = server.group("bakers", &all).await?;
    server.follow().await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 0);
    assert_eq!(
        (server.stands().await?.len(), server.friends().await?),
        (8, 8)
    );
    server
        .members(&bakers, ScimMembers::Are(Vec::new()))
        .await?;
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 5);
    assert_eq!(
        (server.stands().await?.len(), server.friends().await?),
        (5, 5)
    );

    // The other way round it takes something: a member is less than an admin.
    let server = Listed::new("cooks=a:member:follow bakers=a:admin:follow").await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    server.group("cooks", &all).await?;
    let bakers = server.group("bakers", &all).await?;
    server.follow().await?;
    server
        .members(&bakers, ScimMembers::Are(Vec::new()))
        .await?;
    assert_eq!(server.access().await?.held_count, 5);
    server.test.close().await
}

/// Nobody has ever named the groups of these people, and their places say a group whose rule is gone. That they join another
/// group is no word about these places.
#[tokio::test]
async fn whoever_was_never_named_keeps_the_place_by_the_rule_of_now() -> Result<()> {
    let mut server = Listed::new("everybody=a:member").await?;
    server.friends_are(&["cooks"]).await?;
    let people = everybody(&server).await?;
    let all: Vec<_> = people.iter().collect();
    server.group("everybody", &all).await?;
    server.group("cooks", &all).await?;
    server.follow().await?;
    server.friends_are(&["bakers"]).await?;
    let never = "UPDATE identities SET provider_groups = NULL, follow_due_at = NULL";
    server.test.run(never, &[]).await?;
    server.group("others", &all).await?;
    server.follow().await?;
    assert_eq!(server.friends().await?, 8);
    server.test.close().await
}

/// The same, but the rule that gave the place is still there. Then it is by that group alone, and nobody takes them for being
/// in the other one that fills it: who leaves it loses the place.
#[tokio::test]
async fn whoever_was_never_named_has_the_place_by_the_group_that_it_names() -> Result<()> {
    let mut server = Listed::new("everybody=a:member").await?;
    server.friends_are(&["cooks", "bakers"]).await?;
    let ben = server.add("Ben").await?;
    server.group("everybody", &[&ben]).await?;
    let cooks = server.group("cooks", &[&ben]).await?;
    server.follow().await?;
    assert_eq!(server.friends().await?, 1);
    let never =
        "UPDATE identities SET provider_groups = NULL, follow_due_at = NULL, last_used_at = now()";
    server.test.run(never, &[]).await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&ben])))
        .await?;
    server.follow().await?;
    assert_eq!(server.friends().await?, 0);
    server.test.close().await
}
