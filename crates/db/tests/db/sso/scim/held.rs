//! The list would take something from too many people at once.

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, ScimDecision, ScimHeldAccount};
use zettel_db::sso::{ScimMembers, ScimPerson};
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, is_active};
use crate::identity::still_waits;
use crate::support::refused_as;

const NAMES: [&str; 8] = ["Ana", "Ben", "Cleo", "Dan", "Eve", "Finn", "Gil", "Hana"];

async fn everybody(server: &Listed) -> Result<Vec<ScimPerson>> {
    let mut people = Vec::new();
    for name in NAMES {
        people.push(server.add(name).await?);
    }
    server.all_were_here().await?;
    Ok(people)
}

async fn held(server: &Listed) -> Result<Vec<String>> {
    let held = server.access().await?.held;
    Ok(held
        .iter()
        .map(|it| it.display_name.as_str().to_owned())
        .collect())
}

async fn seen(server: &Listed) -> Result<String> {
    Ok(server.access().await?.held_seen)
}

async fn decide(server: &Listed, seen: &str, decision: ScimDecision) -> Option<ApiErrorCode> {
    let decided = server
        .db
        .decide_about_held(&server.root, ISSUER, (decision, seen));
    refused_as(decided.await)
}

/// A wrong filter at the provider: it has nobody as active any more. The first three are suspended, and all others go on
/// until an admin says so. The admin was shown as many as there are.
#[tokio::test]
async fn when_everybody_goes_at_once_most_of_them_stay() -> Result<()> {
    for decision in [ScimDecision::Apply, ScimDecision::Keep] {
        let server = Listed::new("").await?;
        let people = everybody(&server).await?;
        for (n, person) in people.iter().enumerate() {
            if n % 2 == 0 {
                server.change(person, &is_active(false)).await?;
            } else {
                server
                    .db
                    .delete_scim_person(&server.caller, person.id)
                    .await?;
            }
        }
        // It says so again and again.
        server.change(&people[4], &is_active(false)).await?;
        let expected = |mark: &str| {
            let marked = |(n, name): (usize, &str)| match n < 3 {
                true => format!("{name} (suspended)"),
                false => format!("{name}{mark}"),
            };
            NAMES
                .into_iter()
                .enumerate()
                .map(marked)
                .collect::<Vec<_>>()
        };
        assert_eq!(server.accounts().await?, expected(""));
        assert_eq!(held(&server).await?, NAMES[3..]);

        let shown = seen(&server).await?;
        // Somebody goes on at the provider while the admin looks.
        server.change(&people[6], &is_active(true)).await?;
        let late = decide(&server, &shown, decision).await;
        assert_eq!(late, Some(ApiErrorCode::Conflict));
        server.change(&people[6], &is_active(false)).await?;
        let shown = seen(&server).await?;
        assert_eq!(decide(&server, &shown, decision).await, None);
        let again = decide(&server, &shown, decision).await;
        assert_eq!(again, Some(ApiErrorCode::Conflict), "nobody is held");
        assert!(held(&server).await?.is_empty());
        let mark = match decision {
            ScimDecision::Apply => " (suspended)",
            ScimDecision::Keep => "",
        };
        assert_eq!(server.accounts().await?, expected(mark));
        // What was decided stays so when the list says the same once more.
        server.change(&people[4], &is_active(false)).await?;
        assert_eq!(server.accounts().await?, expected(mark));
        server.test.close().await?;
    }
    Ok(())
}

/// Somebody put the filter right. Nobody has to decide anything, and whoever was suspended is back.
#[tokio::test]
async fn whoever_is_held_goes_on_when_the_list_is_right_again() -> Result<()> {
    let server = Listed::new("").await?;
    let people = everybody(&server).await?;
    for person in &people {
        server.change(person, &is_active(false)).await?;
    }
    assert_eq!(held(&server).await?.len(), 5);
    for person in &people {
        server.change(person, &is_active(true)).await?;
    }
    assert!(held(&server).await?.is_empty());
    assert_eq!(server.accounts().await?, NAMES);
    server.test.close().await
}

/// The same for a group that is emptied, by which most would lose a workspace with all that they have there.
#[tokio::test]
async fn an_emptied_group_takes_something_from_a_few_only() -> Result<()> {
    for decision in [ScimDecision::Apply, ScimDecision::Keep] {
        let server = Listed::new("cooks=a:member:follow").await?;
        let people = everybody(&server).await?;
        let all: Vec<&ScimPerson> = people.iter().collect();
        let cooks = server.group("cooks", &all).await?;
        server.group("everybody", &all).await?;
        server.follow().await?;
        assert_eq!(server.stands().await?.len(), 8);
        server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
        server.follow().await?;
        assert_eq!(server.stands().await?.len(), 5);
        let first = server.access().await?.held.remove(0);
        assert_eq!(
            (first.account, first.groups),
            (ScimHeldAccount::Stays, vec!["cooks".to_owned()])
        );

        // One of them is put back at the provider, and is held no more.
        let back = people.last().map(|person| vec![person.id]);
        server
            .members(&cooks, ScimMembers::Add(back.unwrap_or_default()))
            .await?;
        assert_eq!(held(&server).await?.len(), 4);
        let shown = seen(&server).await?;
        assert_eq!(decide(&server, &shown, decision).await, None);
        server.follow().await?;
        let left = match decision {
            ScimDecision::Apply => 1,
            ScimDecision::Keep => 5,
        };
        assert_eq!(server.stands().await?.len(), left);
        server.test.close().await?;
    }
    Ok(())
}

/// An hour later the next few may go, and in a large server a quarter may at once.
#[tokio::test]
async fn a_few_an_hour_and_a_quarter_of_many_may_go() -> Result<()> {
    let server = Listed::new("").await?;
    let people = everybody(&server).await?;
    let later = "UPDATE scim_people SET suspended_at = suspended_at - interval '61 minutes'";
    for (n, person) in people.iter().take(6).enumerate() {
        if n == 3 {
            server.test.run(later, &[]).await?;
        }
        server.change(person, &is_active(false)).await?;
    }
    assert!(held(&server).await?.is_empty());

    let mut many = Vec::new();
    for n in 0..24 {
        many.push(server.add(&format!("Zoe{n}")).await?);
    }
    server.all_were_here().await?;
    server.test.run(later, &[]).await?;
    for person in many.iter().take(9) {
        server.change(person, &is_active(false)).await?;
    }
    // 32 people have an account that they use.
    assert_eq!(held(&server).await?.len(), 1);
    server.test.close().await
}

/// Two admins of the server are held, and they are all there are. The second one stays, and that is what is shown.
#[tokio::test]
async fn the_last_admin_is_shown_as_somebody_who_stays() -> Result<()> {
    let server = Listed::new("").await?;
    let people = everybody(&server).await?;
    for person in &people {
        server.change(person, &is_active(false)).await?;
    }
    let admins = "UPDATE users SET instance_role = CASE WHEN display_name IN ('Gil', 'Hana') THEN 'admin' ELSE 'user' END
                   WHERE display_name <> 'Root'";
    server.test.run(admins, &[]).await?;
    let root = "UPDATE users SET disabled_at = now() WHERE display_name = 'Root'";
    let shown = server.access().await?;
    let of = |shown: &zettel_api::ScimAccess| {
        let held = shown.held.iter();
        held.filter(|it| it.account != ScimHeldAccount::IsSuspended)
            .count()
    };
    assert_eq!(of(&shown), 0, "Root is there");
    server.test.run(root, &[]).await?;
    let shown = server.access().await?;
    assert_eq!((of(&shown), shown.held_count), (1, 5));
    let back = "UPDATE users SET disabled_at = NULL WHERE display_name = 'Root'";
    server.test.run(back, &[]).await?;
    let late = decide(&server, &shown.held_seen, ScimDecision::Apply).await;
    assert_eq!(late, Some(ApiErrorCode::Conflict));
    server.test.close().await
}

/// A group of a thousand is emptied with one request. A quarter goes, and an admin decides about all others, two hundred at
/// a time, as they are shown.
#[tokio::test]
async fn a_thousand_are_decided_about_in_pieces() -> Result<()> {
    let server = Listed::new("").await?;
    let many = "WITH new AS (INSERT INTO users (id, email, display_name, let_in)
                    SELECT gen_random_uuid(), 'new-' || n || '@example.org', 'New ' || n, 'by_provider'
                      FROM generate_series(1, 1000) AS n RETURNING id, email),
                 p AS (INSERT INTO scim_people (id, issuer, subject, user_name, is_active)
                    SELECT gen_random_uuid(), $1, email, email, TRUE FROM new RETURNING id),
                 i AS (INSERT INTO identities (issuer, subject, user_id, provider_groups)
                    SELECT $1, email, id, '{}' FROM new),
                 m AS (INSERT INTO memberships (workspace_id, user_id, role)
                    SELECT w.id, new.id, 'member' FROM new, workspaces w WHERE w.slug = 'a')
                INSERT INTO membership_rules (workspace_id, user_id, provider_group, role, follows)
                SELECT w.id, new.id, 'cooks', 'member', TRUE FROM new, workspaces w WHERE w.slug = 'a'";
    server.test.run(many, &[ISSUER]).await?;
    let all = "SELECT id::text FROM scim_people";
    let all = server.test.texts(all, &[]).await?.into_iter().flatten();
    let all: Vec<uuid::Uuid> = all.map(|id| id.parse()).collect::<Result<_, _>>()?;
    let cooks = server.group("cooks", &[]).await?;
    server.members(&cooks, ScimMembers::Add(all)).await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    let mut left = Vec::new();
    loop {
        let access = server.access().await?;
        if access.held.is_empty() {
            break;
        }
        left.push((access.held_count, access.held.len()));
        let done = decide(&server, &access.held_seen, ScimDecision::Apply).await;
        assert_eq!(done, None);
    }
    assert_eq!(left, [(750, 200), (550, 200), (350, 200), (150, 150)]);
    let still = "SELECT subject FROM identities WHERE provider_groups <> '{}'";
    assert!(server.test.texts(still, &[]).await?.is_empty());
    server.test.close().await
}

/// Whoever is held waits for the admin, also when nobody else has lost anything for hours and the list says more.
#[tokio::test]
async fn whoever_is_held_stays_so_until_somebody_decides() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow bakers=b:member:follow").await?;
    let people = everybody(&server).await?;
    let all: Vec<&ScimPerson> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    let bakers = server.group("bakers", &all).await?;
    server.follow().await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    server
        .members(&bakers, ScimMembers::Remove(ids(&all[..3])))
        .await?;
    let later = "UPDATE scim_people SET lost_at = lost_at - interval '2 hours'";
    server.test.run(later, &[]).await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&all)))
        .await?;
    assert_eq!(held(&server).await?, NAMES[3..]);
    server.test.close().await
}

/// The provider answers about somebody while the yes is carried out, and names another group. So something is different
/// afterwards that nobody was shown: all of it is taken back, and the admin looks again.
#[tokio::test]
async fn a_yes_that_does_something_else_after_all_is_taken_back() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow bakers=b:member:follow").await?;
    let people = everybody(&server).await?;
    let all: Vec<&ScimPerson> = people.iter().collect();
    let cooks = server.group("cooks", &all).await?;
    let bakers = server.group("bakers", &all).await?;
    server.follow().await?;
    for group in [&cooks, &bakers] {
        server.members(group, ScimMembers::Are(Vec::new())).await?;
    }
    let shown = seen(&server).await?;
    let mut answer = server.test.pool().begin().await?;
    let hana = "SELECT id FROM users WHERE display_name = 'Hana' FOR UPDATE";
    sqlx::query(hana).execute(&mut *answer).await?;
    let (db, root) = (server.db.clone(), server.root.clone());
    let mut admin: JoinSet<Option<ApiErrorCode>> = JoinSet::new();
    admin.spawn(async move {
        let yes = (ScimDecision::Apply, shown.as_str());
        refused_as(db.decide_about_held(&root, ISSUER, yes).await)
    });
    still_waits(&server.test, &mut admin, 1).await?;
    let said = "UPDATE identities SET provider_groups = '{bakers,cooks,guests}'
                 WHERE user_id = (SELECT id FROM users WHERE display_name = 'Hana')";
    sqlx::query(said).execute(&mut *answer).await?;
    answer.commit().await?;
    let decided = admin.join_next().await.transpose()?.flatten();
    assert_eq!(decided, Some(ApiErrorCode::Conflict));
    assert_eq!(held(&server).await?.len(), 5, "as before");
    server.test.close().await
}
