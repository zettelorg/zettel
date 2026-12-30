//! What silence says once the provider has gone through all that it has, and that it takes nothing by itself.

use anyhow::Result;
use zettel_api::{ApiErrorCode, ScimDecision, ScimGone, ScimHeldAccount};
use zettel_db::sso::{ScimMembers, ScimPerson, ScimWanted};
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, ids, said};
use crate::support::refused_as;

impl Listed {
    /// As authentik does all of it: it reads the whole list, sends every person, and then looks at every group.
    async fn sends_all(&self, people: &[&str]) -> Result<Vec<ScimPerson>> {
        self.db
            .scim_people(&self.caller, &ScimWanted::All, (0, 50))
            .await?;
        let mut sent = Vec::new();
        for name in people {
            sent.push(self.add(name).await?);
        }
        let groups = self
            .db
            .scim_groups(&self.caller, &ScimWanted::All, (0, 50))
            .await?;
        for group in groups.items {
            let wanted = ScimWanted::Id(group.id);
            self.db.scim_groups(&self.caller, &wanted, (0, 1)).await?;
        }
        Ok(sent)
    }

    async fn some_time_passes(&self) -> Result<()> {
        for sql in [
            "UPDATE scim_access SET round_at = round_at - interval '11 minutes',
                                    settled_round_at = settled_round_at - interval '11 minutes'",
            "UPDATE scim_people SET sent_at = sent_at - interval '11 minutes', vouched_at = vouched_at - interval '11 minutes'",
            "UPDATE scim_groups SET checked_at = checked_at - interval '11 minutes'",
            "UPDATE identities SET groups_named_at = groups_named_at - interval '11 minutes'",
        ] {
            self.test.run(sql, &[]).await?;
        }
        Ok(())
    }

    /// `name gone groups`, of everybody who is shown.
    async fn shown(&self) -> Result<Vec<String>> {
        let held = self.access().await?.held;
        Ok(held
            .iter()
            .map(|it| {
                format!(
                    "{} {:?} {}",
                    it.display_name.as_str(),
                    it.gone,
                    it.unsaid_groups.join(",")
                )
            })
            .collect())
    }

    async fn says(&self, decision: ScimDecision) -> Result<()> {
        let seen = self.access().await?.held_seen;
        let decided = (decision, seen.as_str());
        Ok(self
            .db
            .decide_about_held(&self.root, ISSUER, decided)
            .await?)
    }
}

/// She was deleted there, and nobody here heard it, or a backup from before that was put back. No later synchronisation
/// mentions her. Nothing happens to her account by itself, and an admin sees her.
#[tokio::test]
async fn whoever_is_not_sent_any_more_is_shown() -> Result<()> {
    for decision in [ScimDecision::Apply, ScimDecision::Keep] {
        let server = Listed::new("").await?;
        for name in ["Ana", "Ben", "Cleo"] {
            server.add(name).await?;
        }
        server.all_were_here().await?;
        server.some_time_passes().await?;
        server.sends_all(&["Ana", "Ben"]).await?;
        // It may be in the middle of it.
        assert!(!server.db.settle_scim_round(ISSUER).await?);
        assert!(server.shown().await?.is_empty());
        server.some_time_passes().await?;
        assert!(server.db.settle_scim_round(ISSUER).await?);
        assert!(!server.db.settle_scim_round(ISSUER).await?, "once");
        assert_eq!(server.accounts().await?, ["Ana", "Ben", "Cleo"]);
        assert_eq!(server.shown().await?, ["Cleo NotSent "]);
        let access = server.access().await?;
        assert!(access.last_complete_at.is_some());
        assert_eq!(access.held[0].account, ScimHeldAccount::IsSuspended);

        assert_eq!(access.unlisted, 0);
        server.says(decision).await?;
        assert!(server.shown().await?.is_empty());
        // Whoever stays by the word of an admin is counted among those whom the list is not about.
        let stays = u32::from(decision == ScimDecision::Keep);
        assert_eq!(server.access().await?.unlisted, stays);
        // The same silence is no news, and is not asked about again.
        server.some_time_passes().await?;
        server.sends_all(&["Ana", "Ben"]).await?;
        server.some_time_passes().await?;
        assert!(server.db.settle_scim_round(ISSUER).await?);
        assert!(server.shown().await?.is_empty());
        let cleo = match decision {
            ScimDecision::Apply => "Cleo (suspended)",
            ScimDecision::Keep => "Cleo",
        };
        assert_eq!(server.accounts().await?, ["Ana", "Ben", cleo]);
        // The provider has her after all.
        server.add("Cleo").await?;
        assert_eq!(server.accounts().await?, ["Ana", "Ben", "Cleo"]);
        server.test.close().await?;
    }
    Ok(())
}

/// Half of the requests did not arrive, or somebody only looked at the list, or it has never looked at a group. Whoever did
/// not come then may come in a moment.
#[tokio::test]
async fn what_is_not_complete_says_nothing() -> Result<()> {
    let server = Listed::new("").await?;
    for name in ["Ana", "Ben", "Cleo", "Dan", "Eve"] {
        server.add(name).await?;
    }
    for name in ["cooks", "bakers", "guests"] {
        server.group(name, &[]).await?;
    }
    server.some_time_passes().await?;
    server
        .db
        .scim_people(&server.caller, &ScimWanted::All, (0, 50))
        .await?;
    server.some_time_passes().await?;
    assert!(
        !server.db.settle_scim_round(ISSUER).await?,
        "it was only read"
    );
    server.sends_all(&["Ana", "Ben"]).await?;
    server.some_time_passes().await?;
    assert!(
        !server.db.settle_scim_round(ISSUER).await?,
        "most are missing"
    );
    server
        .db
        .scim_people(&server.caller, &ScimWanted::All, (0, 50))
        .await?;
    for name in ["Ana", "Ben", "Cleo", "Dan"] {
        server.add(name).await?;
    }
    server.some_time_passes().await?;
    assert!(
        !server.db.settle_scim_round(ISSUER).await?,
        "no group has come"
    );
    assert_eq!(server.access().await?.held_count, 0);
    server.sends_all(&["Ana", "Ben", "Cleo"]).await?;
    server.some_time_passes().await?;
    assert!(server.db.settle_scim_round(ISSUER).await?);
    assert_eq!(server.shown().await?, ["Dan NotSent ", "Eve NotSent "]);
    server.test.close().await
}

/// He had signed in and was given a workspace, and has left the group since. Then the list comes for the first time, with
/// the group and without him: that is no word about him, so he keeps it, and an admin decides.
#[tokio::test]
async fn a_group_that_somebody_left_before_the_list_came_is_shown() -> Result<()> {
    for is_known in [true, false] {
        let server = Listed::new("cooks=a:member:follow").await?;
        let ben = server.add("Ben").await?;
        server.group("cooks", &[&ben]).await?;
        server.follow().await?;
        // Now as if he had come by himself, with a group in his token or without a word about groups.
        server.db.turn_scim_off(&server.root).await?;
        let secret = (&super::secret(1), zettel_api::OldScimSecret::EndsNow);
        server
            .db
            .make_scim_secret(&server.root, ISSUER, secret)
            .await?;
        let groups = if is_known { "known" } else { "" };
        let sql = "UPDATE identities SET provider_groups = CASE WHEN $1 = 'known' THEN '{cooks,others}'::text[] END,
                                         old_groups = '{}', groups_named_at = now() - interval '1 day',
                                         made_by_list = FALSE, last_used_at = now(), follow_due_at = NULL";
        server.test.run(sql, &[groups]).await?;

        let cleo = said("Cleo")?;
        server.sends_all(&["Ben"]).await?;
        let cleo = server.db.add_scim_person(&server.caller, &cleo).await?;
        server.group("cooks", &[&cleo]).await?;
        server.some_time_passes().await?;
        assert!(server.db.settle_scim_round(ISSUER).await?);
        server.follow().await?;
        assert_eq!(server.stands().await?, ["a Ben member", "a Cleo member"]);
        assert_eq!(server.shown().await?, ["Ben No cooks"]);
        server.says(ScimDecision::Keep).await?;
        assert!(server.shown().await?.is_empty());

        // The provider puts him in and takes him out, and that is a word.
        let ben = server.add("Ben").await?;
        let cooks = server.group("cooks", &[&ben]).await?;
        server
            .members(&cooks, ScimMembers::Remove(ids(&[&ben])))
            .await?;
        server.follow().await?;
        assert_eq!(server.stands().await?, ["a Cleo member"]);
        server.test.close().await?;
    }
    Ok(())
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

/// Somebody signs in while an admin looks, and the token names the group: he is in it, and nobody has to decide.
#[tokio::test]
async fn a_newer_word_ends_the_question() -> Result<()> {
    let server = Listed::new("cooks=a:member:follow").await?;
    let ben = server.add("Ben").await?;
    let cooks = server.group("cooks", &[&ben]).await?;
    server.follow().await?;
    server.db.delete_scim_person(&server.caller, ben.id).await?;
    server.sends_all(&["Ben"]).await?;
    server.some_time_passes().await?;
    assert!(server.db.settle_scim_round(ISSUER).await?);
    assert_eq!(server.shown().await?, ["Ben No cooks"]);
    let seen = server.access().await?.held_seen;
    server
        .members(&cooks, ScimMembers::Add(ids(&[&ben])))
        .await?;
    assert!(server.shown().await?.is_empty());
    let late = (ScimDecision::Apply, seen.as_str());
    let late = server
        .db
        .decide_about_held(&server.root, ISSUER, late)
        .await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::Conflict));
    assert_eq!(
        server
            .access()
            .await?
            .held
            .iter()
            .filter(|it| it.gone != ScimGone::No)
            .count(),
        0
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

/// He was on the list without an account, and made one by signing in, with a token that names no groups. After the next
/// complete synchronisation he has what the groups on the list give, although the provider finds nothing to change there.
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
    server
        .db
        .scim_people(&server.caller, &ScimWanted::All, (0, 9))
        .await?;
    server.db.add_scim_person(&server.caller, &change).await?;
    server.some_time_passes().await?;
    assert!(server.db.settle_scim_round(ISSUER).await?);
    server.follow().await?;
    assert_eq!(server.stands().await?, ["a Ben member"]);
    server.test.close().await
}
