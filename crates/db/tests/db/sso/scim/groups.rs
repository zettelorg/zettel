//! Groups on the list, and what the rules make of them.

use anyhow::Result;
use zettel_db::sso::{Admit, ScimGroupChange, ScimMembers, ScimWanted};

use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, is_active};
use crate::sso::support::{Claims, rules, secret, session, user};

const RULES: &str = "cooks=a:member:follow bakers=b:guest:follow";

/// Somebody who was never here has their workspaces, and their first sign-in changes nothing about that.
#[tokio::test]
async fn whoever_is_in_a_group_has_what_the_rules_give() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let (ben, cleo) = (server.add("Ben").await?, server.add("Cleo").await?);
    let cooks = server.group("cooks", &[&ben, &cleo]).await?;
    server.group("bakers", &[&cleo]).await?;
    server.follow().await?;
    assert_eq!(
        server.stands().await?,
        ["a Ben member", "a Cleo member", "b Cleo guest"]
    );

    // She is in another one all the time, so leaving this one says something.
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    assert_eq!(server.follow().await?, 1);
    assert_eq!(server.stands().await?, ["a Ben member", "b Cleo guest"]);
    // The same once more changes nothing, and nobody is looked at for it.
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    server
        .members(&cooks, ScimMembers::Add(ids(&[&ben])))
        .await?;
    assert_eq!(server.follow().await?, 0);
    server.test.close().await
}

/// Their only group: the list says so itself, so it is no answer that has forgotten to name one. An answer that names none
/// takes nothing away, also then.
#[tokio::test]
async fn whoever_leaves_their_only_group_loses_what_it_gave() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let (ben, cleo) = (server.add("Ben").await?, server.add("Cleo").await?);
    let cooks = server.group("cooks", &[&ben, &cleo]).await?;
    server.follow().await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Ben member"]);

    let (claims, token, rules) = (Claims::of("Ben")?, secret(1), rules());
    let (person, admit) = (claims.person(), Admit::Known);
    let came = server
        .db
        .sso_sign_in(&person, &rules, admit, session(&token));
    user(came.await?)?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Ben member"]);
    // The whole group is gone, and he was in no other.
    let gone = server.db.delete_scim_group(&server.caller, cooks.id);
    gone.await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, Vec::<String>::new());
    server.test.close().await
}

/// The list comes piece by piece. A group that is not there yet is none that somebody has left. The provider named both at
/// a sign-in before.
#[tokio::test]
async fn a_group_that_has_not_come_yet_takes_nothing() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    let said = "UPDATE identities SET provider_groups = '{bakers,cooks}', follow_due_at = now()";
    server.test.run(said, &[]).await?;
    server.follow().await?;
    let both = ["a Cleo member", "b Cleo guest"];
    assert_eq!(server.stands().await?, both);

    let cooks = server.group("cooks", &[]).await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    server
        .members(&cooks, ScimMembers::Add(ids(&[&cleo])))
        .await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, both);
    // Nobody has ever named the groups of this account. That it leaves one is said now, and nothing about the other.
    server
        .test
        .run("UPDATE identities SET provider_groups = NULL", &[])
        .await?;
    server.members(&cooks, ScimMembers::Are(Vec::new())).await?;
    assert_eq!(server.follow().await?, 1);
    assert_eq!(server.stands().await?, ["b Cleo guest"]);
    server.test.close().await
}

/// A group that goes, or gets another name, is left by everybody in it. One of the same name keeps them in.
#[tokio::test]
async fn a_group_that_goes_takes_what_it_gave() -> Result<()> {
    for how in ["deleted", "renamed", "two of a name"] {
        let server = Listed::new(RULES).await?;
        let cleo = server.add("Cleo").await?;
        let cooks = server.group("cooks", &[&cleo]).await?;
        server.group("bakers", &[&cleo]).await?;
        server.follow().await?;
        let twin = ScimGroupChange {
            external_id: Some("another".to_owned()),
            name: Some("cooks".to_owned()),
            members: vec![ScimMembers::Add(ids(&[&cleo]))],
        };
        if how == "two of a name" {
            server.db.add_scim_group(&server.caller, &twin).await?;
        }
        if how == "renamed" {
            let name = ScimGroupChange {
                name: Some("chefs".to_owned()),
                ..ScimGroupChange::default()
            };
            server
                .db
                .change_scim_group(&server.caller, cooks.id, &name)
                .await?;
        } else {
            server
                .db
                .delete_scim_group(&server.caller, cooks.id)
                .await?;
        }
        server.follow().await?;
        let left = server.stands().await?;
        if how == "two of a name" {
            assert_eq!(left, ["a Cleo member", "b Cleo guest"]);
        } else {
            assert_eq!(left, ["b Cleo guest"], "{how}");
        }
        server.test.close().await?;
    }
    Ok(())
}

/// Whoever is suspended is looked at when they are back, for the groups that they have then.
#[tokio::test]
async fn whoever_is_away_is_looked_at_when_they_are_back() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&cleo]).await?;
    server.group("bakers", &[&cleo]).await?;
    server.follow().await?;
    server.change(&cleo, &is_active(false)).await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    assert_eq!(server.follow().await?, 0);
    assert_eq!(server.stands().await?, ["a Cleo member", "b Cleo guest"]);
    server.change(&cleo, &is_active(true)).await?;
    assert_eq!(server.follow().await?, 1);
    assert_eq!(server.stands().await?, ["b Cleo guest"]);
    server.test.close().await
}

/// The answer to an older question comes late, and names a group that she has left since.
#[tokio::test]
async fn an_older_word_about_groups_gives_nothing_back() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&cleo]).await?;
    server.group("bakers", &[&cleo]).await?;
    let late = server
        .db
        .due_to_follow(zettel_test_support::fixtures::ISSUER, 1)
        .await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    server.follow().await?;
    let rules = zettel_db::sso::GroupRules {
        issuer: zettel_test_support::fixtures::ISSUER,
        workspaces: &server.rules,
        groups: &[],
    };
    for due in late {
        let groups = Some(due.groups());
        server.db.follow_groups(due.user, rules, groups).await?;
    }
    assert_eq!(server.stands().await?, ["b Cleo guest"]);
    server.test.close().await
}

#[tokio::test]
async fn a_group_is_found_by_its_name_and_shows_who_is_in_it() -> Result<()> {
    let server = Listed::new("").await?;
    let (ben, cleo) = (server.add("Ben").await?, server.add("Cleo").await?);
    let made = server.group("cooks", &[&ben, &cleo]).await?;
    // The same group once more, and somebody whom nobody knows.
    let again = server.group("cooks", &[&ben]).await?;
    assert_eq!(again, made);
    let nobody = server
        .members(&made, ScimMembers::Add(vec![uuid::Uuid::now_v7()]))
        .await?;
    assert_eq!(nobody.members, ids(&[&ben, &cleo]));
    let named = ScimWanted::Named("COOKS".to_owned());
    let found = server
        .db
        .scim_groups(&server.caller, &named, (0, 5))
        .await?;
    assert_eq!((found.total, &found.items[0]), (1, &made));
    let bakers = server.group("bakers", &[&cleo]).await?;
    for (wanted, expected) in [
        (ScimWanted::All, vec![&made, &bakers]),
        (ScimWanted::Id(bakers.id), vec![&bakers]),
        (ScimWanted::Id(cleo.id), vec![]),
        (ScimWanted::External("id-of-cooks".to_owned()), vec![&made]),
        (ScimWanted::External("cooks".to_owned()), vec![]),
        (ScimWanted::Named("nobody".to_owned()), vec![]),
    ] {
        let found = server.db.scim_groups(&server.caller, &wanted, (0, 5));
        let found = found.await?;
        assert_eq!(found.total, u64::try_from(expected.len())?, "{wanted:?}");
        assert_eq!(
            found.items.iter().collect::<Vec<_>>(),
            expected,
            "{wanted:?}"
        );
    }
    server.db.delete_scim_person(&server.caller, ben.id).await?;
    let found = server
        .db
        .scim_groups(&server.caller, &named, (0, 5))
        .await?;
    assert_eq!(found.items[0].members, ids(&[&cleo]));
    server.test.close().await
}

/// Something is said about her while the server looks at the rules for what was said before.
#[tokio::test]
async fn whoever_is_spoken_of_again_is_looked_at_again() -> Result<()> {
    let server = Listed::new(RULES).await?;
    let cleo = server.add("Cleo").await?;
    server.group("cooks", &[&cleo]).await?;
    let before = server.db.due_to_follow(ISSUER, 9).await?;
    server.group("bakers", &[&cleo]).await?;
    for due in &before {
        server.db.was_followed(ISSUER, due).await?;
        server.db.is_due_later(ISSUER, due).await?;
    }
    assert_eq!(server.follow().await?, 1);
    assert_eq!(server.stands().await?, ["a Cleo member", "b Cleo guest"]);
    server.test.close().await
}
