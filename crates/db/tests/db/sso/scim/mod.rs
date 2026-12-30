//! What the provider says about people and groups by itself. Here the provider is a function of the test.

mod access;
mod apart;
mod back;
mod groups;
mod held;
mod large;
mod newer;
mod people;
mod shown;
mod silent;
mod twice;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{GroupFill, GroupRule, OldScimSecret, ScimAccess, ScimSecret};
use zettel_db::sso::{
    GroupRules, ScimCaller, ScimGroup, ScimGroupChange, ScimMembers, ScimPerson, ScimPersonChange,
    ScimWanted,
};
use zettel_db::{Db, DbError, InstanceAdmin, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, World};

use crate::support::{group_rules, session, world};

/// A server with two workspaces, `a` and `b`, that the provider may write to.
struct Listed {
    test: TestDb,
    world: World,
    db: Db,
    root: InstanceAdmin,
    caller: ScimCaller,
    /// Of the settings.
    rules: Vec<GroupRule>,
    fills: Vec<GroupFill>,
}

fn secret(n: u8) -> SecretHash<ScimSecret> {
    SecretHash::of(&ScimSecret::from_bytes(&[n; 32]))
}

/// As the provider sends somebody of this name.
fn said(name: &str) -> Result<ScimPersonChange> {
    let low = name.to_lowercase();
    Ok(ScimPersonChange {
        subject: Some(format!("subject-of-{low}@example.org")),
        user_name: Some(low.clone()),
        name: Some(name.to_owned().try_into()?),
        email: Some(format!("{low}@example.org").try_into()?),
        is_active: Some(true),
    })
}

fn is_active(is_active: bool) -> ScimPersonChange {
    ScimPersonChange {
        is_active: Some(is_active),
        ..ScimPersonChange::default()
    }
}

impl Listed {
    async fn new(rules: &str) -> Result<Self> {
        let (test, world, db) = world().await?;
        let root = session(&db, &world.instance_admin).await?;
        let root = root.and_then(|it| it.instance_admin());
        let root = root.context("an admin")?;
        db.make_scim_secret(&root, ISSUER, (&secret(1), OldScimSecret::EndsNow))
            .await?;
        Ok(Self {
            caller: db.admit_scim(secret(1), ISSUER).await?,
            rules: group_rules(rules)?,
            fills: Vec::new(),
            test,
            world,
            db,
            root,
        })
    }

    async fn add(&self, name: &str) -> Result<ScimPerson> {
        Ok(self.db.add_scim_person(&self.caller, &said(name)?).await?)
    }

    async fn change(
        &self,
        person: &ScimPerson,
        change: &ScimPersonChange,
    ) -> Result<ScimPerson, DbError> {
        self.db
            .change_scim_person(&self.caller, person.id, change)
            .await
    }

    async fn group(&self, name: &str, people: &[&ScimPerson]) -> Result<ScimGroup> {
        let change = ScimGroupChange {
            external_id: Some(format!("id-of-{name}")),
            name: Some(name.to_owned()),
            members: vec![ScimMembers::Add(ids(people))],
        };
        Ok(self.db.add_scim_group(&self.caller, &change).await?)
    }

    async fn members(&self, group: &ScimGroup, step: ScimMembers) -> Result<ScimGroup> {
        let change = ScimGroupChange {
            members: vec![step],
            ..ScimGroupChange::default()
        };
        self.db
            .change_scim_group(&self.caller, group.id, &change)
            .await?;
        let wanted = ScimWanted::Id(group.id);
        let mut found = self
            .db
            .scim_groups(&self.caller, &wanted, (0, 1))
            .await?
            .items;
        found.pop().context("the group is gone")
    }

    /// As if everybody who has an account had signed in once.
    async fn all_were_here(&self) -> Result<()> {
        let sql = "UPDATE identities SET last_used_at = now() WHERE last_used_at IS NULL";
        self.test.run(sql, &[]).await?;
        Ok(())
    }

    /// The server starts with these rules for the group `Friends` of the workspace `a`, and has looked at nobody yet.
    async fn friends_are(&mut self, groups: &[&str]) -> Result<()> {
        let fill = |group: &&str| {
            anyhow::Ok(GroupFill {
                group: (*group).to_owned(),
                workspace: "a".to_owned().try_into()?,
                fills: "Friends".to_owned().try_into()?,
            })
        };
        self.fills = groups.iter().map(fill).collect::<Result<_>>()?;
        let provider = zettel_db::sso::Provider {
            issuer: ISSUER,
            admin_group: None,
            fills: &self.fills,
            is_asked_again: false,
        };
        let policy = zettel_api::PasswordSignIn::Everyone;
        self.db.settle_sso(Some(provider), policy).await?;
        Ok(())
    }

    /// How many people a rule has put into that group.
    async fn friends(&self) -> Result<usize> {
        let sql = "SELECT 'x' FROM group_members WHERE provider_group IS NOT NULL";
        Ok(self.test.texts(sql, &[]).await?.len())
    }

    /// Looks at the rules for whoever that is due for, as the server does all the time.
    async fn follow(&self) -> Result<usize> {
        let settings = GroupRules {
            issuer: ISSUER,
            workspaces: &self.rules,
            groups: &self.fills,
        };
        let mut count = 0;
        loop {
            let due = self.db.due_to_follow(ISSUER, 2).await?;
            if due.is_empty() {
                return Ok(count);
            }
            for due in due {
                let all = self.db.sso_rules_with(settings).await?;
                let groups = Some(due.groups());
                self.db.follow_groups(due.user, all.rules(), groups).await?;
                self.db.was_followed(ISSUER, &due).await?;
                count += 1;
            }
        }
    }

    /// `workspace name role`, of everybody whom the provider has made an account for.
    async fn stands(&self) -> Result<Vec<String>> {
        let sql = "SELECT w.slug || ' ' || u.display_name || ' ' || m.role
                     FROM memberships m JOIN users u ON u.id = m.user_id JOIN workspaces w ON w.id = m.workspace_id
                    WHERE u.id IN (SELECT user_id FROM identities) ORDER BY 1";
        Ok(self
            .test
            .texts(sql, &[])
            .await?
            .into_iter()
            .flatten()
            .collect())
    }

    /// The names of those accounts, with a mark at whoever is suspended.
    async fn accounts(&self) -> Result<Vec<String>> {
        let sql = "SELECT display_name || CASE WHEN disabled_by_provider THEN ' (suspended)'
                                               WHEN disabled_at IS NOT NULL THEN ' (disabled)' ELSE '' END
                     FROM users WHERE id IN (SELECT user_id FROM identities) ORDER BY 1";
        Ok(self
            .test
            .texts(sql, &[])
            .await?
            .into_iter()
            .flatten()
            .collect())
    }

    async fn access(&self) -> Result<ScimAccess> {
        let access = self.db.scim_access(&self.root, ISSUER).await?;
        access.context("it is off")
    }

    /// The person on the list with the subject of `actor`, whose account is connected.
    async fn connected(&self, actor: &Actor) -> Result<ScimPerson> {
        actor.connect(self.test.pool(), ISSUER, None).await?;
        let change = ScimPersonChange {
            subject: Some(actor.subject()),
            ..ScimPersonChange::default()
        };
        Ok(self.db.add_scim_person(&self.caller, &change).await?)
    }
}

fn ids(people: &[&ScimPerson]) -> Vec<Uuid> {
    people.iter().map(|person| person.id).collect()
}
