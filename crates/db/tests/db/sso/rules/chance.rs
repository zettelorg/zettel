//! Random people, groups and rules, from the settings and from the browser, about workspaces that are there and that are
//! not. Whatever comes together: what is shown is exactly what happens, for whoever is shown, and for everybody else
//! nothing does.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{GroupFill, SsoRuleEdit, SsoRulePlace};
use zettel_db::DbError;

use super::{Server, change, fills, joins, makes, remove, shown, stands};
use crate::sso::support::Chance;
use crate::support::group_rules;

const GROUPS: [&str; 4] = ["family", "staff", "others", "*"];
const ROLES: [&str; 3] = ["guest", "member", "admin"];
const EFFECTS: [&str; 2] = ["add", "follow"];
/// Of these, only the first two are there at the beginning.
const WORKSPACES: [&str; 5] = ["a", "b", "c", "d", "e"];
const SETTINGS: [&str; 4] = [
    "",
    "staff=a:guest",
    "*=c:guest:add family=d:member:follow",
    "family=b:admin:follow others=b:guest staff=e:member",
];

struct Run {
    server: Server,
    chance: Chance,
    /// What was shown in all, and with how many yeses.
    effects: usize,
    changes: usize,
}

impl Run {
    async fn sql(&self, sql: &'static str, values: &[&str]) -> Result<()> {
        self.server.test.run(sql, values).await?;
        Ok(())
    }

    /// The groups of some people change at the provider, which is asked about them, and not all of what follows of that
    /// is done yet. Somebody is given a role by hand, or put out.
    async fn life(&mut self) -> Result<()> {
        let people = "SELECT id::text FROM users ORDER BY email";
        let people = self.server.test.texts(people, &[]).await?;
        let people: Vec<String> = people.into_iter().flatten().collect();
        for person in &people {
            match self.chance.below(12) {
                // Nobody has ever heard of their groups, or the provider names none.
                0 => {
                    let none =
                        "UPDATE identities SET provider_groups = NULL WHERE user_id = $1::uuid";
                    self.sql(none, &[person]).await?;
                }
                1 => {
                    let none =
                        "UPDATE identities SET provider_groups = '{}' WHERE user_id = $1::uuid";
                    self.sql(none, &[person]).await?;
                }
                2..=5 => {
                    let of = [
                        self.chance.pick(&GROUPS),
                        self.chance.pick(&["else", "staff"]),
                    ];
                    let said = "UPDATE identities SET provider_groups = string_to_array($2, ',')
                                 WHERE user_id = $1::uuid";
                    self.sql(said, &[person, &of.join(",").replace('*', "stars")])
                        .await?;
                }
                6 => {
                    let role = self.chance.pick(&ROLES);
                    let by_hand = "WITH hand AS (DELETE FROM membership_rules WHERE user_id = $1::uuid)
                                   UPDATE memberships SET role = $2 WHERE user_id = $1::uuid AND role <> 'owner'";
                    self.sql(by_hand, &[person, role]).await?;
                }
                7 => {
                    let out =
                        "DELETE FROM memberships WHERE user_id = $1::uuid AND role <> 'owner'";
                    self.sql(out, &[person]).await?;
                }
                8 => {
                    let turn = "UPDATE users SET disabled_at = CASE WHEN disabled_at IS NULL THEN now() END
                                 WHERE id = $1::uuid AND instance_role <> 'admin'";
                    self.sql(turn, &[person]).await?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn edit(&mut self) -> Result<SsoRuleEdit> {
        let (group, slug) = (self.chance.pick(&GROUPS), self.chance.pick(&WORKSPACES));
        let (role, effect) = (self.chance.pick(&ROLES), self.chance.pick(&EFFECTS));
        let rules = self.server.rules().await?;
        let ids: Vec<String> = rules.iter().map(|it| it.id.0.to_string()).collect();
        match self.chance.below(8) {
            0 => fills(group, slug, "Friends"),
            1 => makes(group, slug, "New"),
            2 | 3 if !ids.is_empty() => {
                let at = usize::try_from(self.chance.below(u64::try_from(ids.len())?))?;
                change(&ids[at], role, effect)
            }
            4 if !ids.is_empty() => {
                let at = usize::try_from(self.chance.below(u64::try_from(ids.len())?))?;
                remove(&ids[at])
            }
            _ => joins(group, slug, role, effect),
        }
    }

    async fn step(&mut self) -> Result<()> {
        self.life().await?;
        let edit = self.edit().await?;
        // Of the same rule twice, and of a workspace that is there, nobody is shown anything.
        let preview = match self.server.preview(&edit).await {
            Ok(preview) => preview,
            Err(DbError::Refused(_)) => return Ok(()),
            Err(error) => return Err(error).with_context(|| format!("{edit:?}")),
        };
        let before = stands(&self.server).await?;
        let settings = self.server.settings();
        let yes =
            self.server
                .db
                .change_sso_rules(&self.server.root, settings, &edit, &preview.seen);
        yes.await
            .with_context(|| format!("{edit:?} was shown as {:?}", shown(&preview)))?;
        let after = stands(&self.server).await?;
        let mut told: BTreeSet<String> = shown(&preview).into_iter().collect();
        if preview.place == SsoRulePlace::WillBeMade {
            told.insert("Root: joins as owner".to_owned());
        }
        let happened = happened(&before, &after);
        ensure!(
            happened == told,
            "{edit:?}: {happened:?} happened, and {told:?} was shown"
        );
        self.effects += told.len();
        self.changes += 1;
        Ok(())
    }
}

/// `name: outcome` for all that is another way than before, read without any code of the server.
fn happened(before: &[String], after: &[String]) -> BTreeSet<String> {
    let read = |all: &[String]| -> Vec<(String, String, String, BTreeSet<String>)> {
        let parts = all.iter().map(|line| {
            let mut words = line.split(' ');
            let mut next = || words.next().unwrap_or_default().to_owned();
            let (slug, name, role, groups) = (next(), next(), next(), next());
            let groups = groups.split(',').filter(|it| !it.is_empty());
            (slug, name, role, groups.map(str::to_owned).collect())
        });
        parts.collect()
    };
    let (before, after) = (read(before), read(after));
    let mut told = BTreeSet::new();
    for (slug, name, role, groups) in &after {
        let was = before.iter().find(|it| (&it.0, &it.1) == (slug, name));
        let none = BTreeSet::new();
        match was {
            None => _ = told.insert(format!("{name}: joins as {role}")),
            Some(was) if was.2 != *role => _ = told.insert(format!("{name}: {} to {role}", was.2)),
            Some(_) => {}
        }
        let had = was.map_or(&none, |was| &was.3);
        told.extend(
            groups
                .difference(had)
                .map(|it| format!("{name}: joins {it}")),
        );
        told.extend(
            had.difference(groups)
                .map(|it| format!("{name}: leaves {it}")),
        );
    }
    for (slug, name, ..) in &before {
        if !after.iter().any(|it| (&it.0, &it.1) == (slug, name)) {
            told.insert(format!("{name}: leaves"));
        }
    }
    told
}

#[tokio::test]
async fn whatever_comes_together_only_what_is_shown_happens() -> Result<()> {
    let from = std::env::var("ZETTEL_SEED")
        .ok()
        .and_then(|it| it.parse().ok());
    let from: u64 = from.unwrap_or(1);
    let (mut effects, mut changes) = (0, 0);
    for seed in from..from + 8 {
        let settings = SETTINGS[usize::try_from(seed % 4)?];
        let mut run = Run {
            server: Server::new("").await?,
            chance: Chance::new(seed),
            effects: 0,
            changes: 0,
        };
        run.server.settings = group_rules(settings)?;
        if seed % 2 == 0 {
            run.server.fills = vec![GroupFill {
                group: "others".to_owned(),
                workspace: "a".to_owned().try_into()?,
                fills: "Friends".to_owned().try_into()?,
            }];
        }
        for step in 0..40 {
            run.step()
                .await
                .with_context(|| format!("seed {seed}, step {step}"))?;
        }
        effects += run.effects;
        changes += run.changes;
        run.server.test.close().await?;
    }
    assert!(
        effects > 200 && changes > 100,
        "{changes} changes with {effects} effects"
    );
    Ok(())
}
