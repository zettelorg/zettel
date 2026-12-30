//! What the provider does not say. Nothing follows from it, and admins see what there is to see.

use anyhow::Result;
use zettel_db::sso::ScimMembers;
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, is_active, said};

impl Listed {
    async fn hours_go_by(&self, hours: &str) -> Result<()> {
        let sql = "UPDATE scim_people SET sent_at = sent_at - $1::text::interval";
        self.test.run(sql, &[&format!("{hours} hours")]).await?;
        Ok(())
    }

    /// `name since`, of everybody whom the page lists as not sent for long.
    async fn silent(&self) -> Result<Vec<String>> {
        let access = self.access().await?;
        assert_eq!(usize::try_from(access.silent_count)?, access.silent.len());
        let silent = access.silent.iter();
        Ok(silent
            .map(|it| format!("{} {}", it.display_name.as_str(), it.sent_since))
            .collect())
    }
}

/// She was deleted there, and nobody here heard it, or a backup from before that was put back. The provider sends the
/// others every few hours and never mentions her again. She keeps what she has, and an admin can see since when it is so.
#[tokio::test]
async fn whoever_was_not_sent_for_long_is_listed_and_loses_nothing() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let mut people = Vec::new();
    for name in ["Ana", "Ben", "Cleo", "Dan", "Eve"] {
        people.push(server.add(name).await?);
    }
    server
        .group("cooks", &people.iter().collect::<Vec<_>>())
        .await?;
    server.follow().await?;
    server.hours_go_by("20").await?;
    // Nobody was sent since, so there is nothing to say about anybody.
    assert!(server.silent().await?.is_empty());
    server.add("Ben").await?;
    assert!(server.silent().await?.is_empty(), "that is not long");
    server.hours_go_by("5").await?;
    server.add("Ana").await?;
    assert_eq!(server.silent().await?, ["Cleo 4", "Dan 3", "Eve 2"]);

    // Whoever is known to be gone is no question, and whoever has no access neither.
    server.change(&people[3], &is_active(false)).await?;
    let disabled = "UPDATE users SET disabled_at = now() WHERE display_name = 'Eve'";
    server.test.run(disabled, &[]).await?;
    assert_eq!(server.silent().await?, ["Cleo 4"]);
    server.hours_go_by("1000").await?;
    for name in ["Ana", "Ben"] {
        server.add(name).await?;
    }
    server.follow().await?;
    assert_eq!(server.access().await?.held_count, 0);
    assert!(server.stands().await?.contains(&"a Cleo member".to_owned()));
    let open = "SELECT 'x' FROM users WHERE display_name = 'Cleo' AND disabled_at IS NULL";
    assert_eq!(server.test.texts(open, &[]).await?.len(), 1);
    server.add("Cleo").await?;
    assert!(server.silent().await?.is_empty());
    server.test.close().await
}

/// He had left the group before the list began, and nobody has ever said it. He keeps what it gave until he signs in or is
/// asked about: the list says who is in a group, and not who has never been.
#[tokio::test]
async fn whoever_left_before_the_list_began_keeps_what_the_group_gave() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let ben = server.add("Ben").await?;
    server.group("cooks", &[&ben]).await?;
    server.follow().await?;
    server.db.turn_scim_off(&server.root).await?;
    let secret = (&super::secret(1), zettel_api::OldScimSecret::EndsNow);
    server
        .db
        .make_scim_secret(&server.root, ISSUER, secret)
        .await?;
    server.add("Ben").await?;
    let cleo = server.add("Cleo").await?;
    server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Ben member", "a Cleo member"]);
    assert_eq!(server.access().await?.held_count, 0);
    let named = "UPDATE identities SET provider_groups = '{others}', old_groups = '{}', follow_due_at = now()
                  WHERE subject = $1";
    server.test.run(named, &[&ben.subject]).await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Cleo member"]);
    server.test.close().await
}

/// A deletion got lost, so the provider does not know her here any more, and takes her out of her groups although she is in
/// them. That is what it says, and it counts.
#[tokio::test]
async fn being_taken_out_of_a_group_counts_whatever_the_reason() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let cleo = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    server
        .members(&cooks, ScimMembers::Remove(ids(&[&cleo])))
        .await?;
    server.follow().await?;
    assert!(server.stands().await?.is_empty());
    assert_eq!(server.accounts().await?, ["Cleo"]);
    server.test.close().await
}

/// He is connected by hand, and no token has ever named a group of his. He is put into one at the provider.
#[tokio::test]
async fn whoever_was_never_said_to_be_in_a_group_gets_what_it_gives() -> Result<()> {
    let server = Listed::new("cooks=b:member:follow").await?;
    let owner = server.world.a.owner.clone();
    let listed = server.connected(&owner).await?;
    server.follow().await?;
    server.group("cooks", &[&listed]).await?;
    assert_eq!(server.follow().await?, 1);
    let stands = server.stands().await?;
    assert_eq!(
        stands.iter().filter(|line| line.starts_with("b ")).count(),
        1,
        "{stands:?}"
    );
    server.test.close().await
}

/// A rule for everybody has let him in, and no group of his was ever named. That he joins one is no reason to take him for
/// somebody whom the rule for everybody is only known from before.
#[tokio::test]
async fn what_everybody_has_is_no_group() -> Result<()> {
    let mut server = Listed::new("*=a:guest:follow").await?;
    let cleo = server.add("Cleo").await?;
    server.follow().await?;
    let never = "UPDATE identities SET provider_groups = NULL";
    server.test.run(never, &[]).await?;
    server.rules = crate::support::group_rules("*=a:member:follow *=b:guest:follow")?;
    server.group("cooks", &[&cleo]).await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Cleo member", "b Cleo guest"]);
    let old = "SELECT 'x' FROM identities WHERE old_groups <> '{}' OR '*' = ANY(provider_groups)";
    assert!(server.test.texts(old, &[]).await?.is_empty());
    server.test.close().await
}

/// He was on the list without an account, and made one by signing in, with a token that names no groups. The next
/// time that the provider sends him he has what the groups on the list give, although it finds nothing to change in those.
#[tokio::test]
async fn the_list_counts_for_whoever_signs_in_past_it() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let mut change = said("Ben")?;
    change.email = None;
    let ben = server.db.add_scim_person(&server.caller, &change).await?;
    server.group("cooks", &[&ben]).await?;
    let token = crate::sso::support::secret(1);
    let (claims, rules) = (
        crate::sso::support::Claims::of("Ben")?,
        crate::sso::support::rules(),
    );
    let session = crate::sso::support::session(&token);
    let person = claims.person();
    let admit = zettel_db::sso::Admit::Anyone;
    let came = server.db.sso_sign_in(&person, &rules, admit, session);
    assert_eq!(crate::sso::support::why(came.await?), None);
    server.db.add_scim_person(&server.caller, &change).await?;
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Ben member"]);
    server.test.close().await
}
