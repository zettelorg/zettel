//! Whatever an admin says yes to is what happens, with random people whom the list takes things from, while other things
//! happen to them as well.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{ScimDecision, ScimGone, ScimHeldAccount};
use zettel_db::sso::ScimMembers;
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, is_active};
use crate::sso::support::Chance;

const NAMES: [&str; 9] = [
    "Ana", "Ben", "Cleo", "Dan", "Eve", "Finn", "Gil", "Hana", "Ida",
];
const GROUPS: [&str; 3] = ["cooks", "bakers", "guests"];

/// `name what`, of everybody who can lose something: an account that is open, a session, or a group.
async fn has(server: &Listed) -> Result<BTreeSet<String>> {
    let sql = "SELECT u.display_name || ' account' FROM users u WHERE u.disabled_at IS NULL
               UNION SELECT u.display_name || ' session' FROM users u JOIN sessions s ON s.user_id = u.id
                       JOIN sso_sessions o ON o.session_id = s.id WHERE u.disabled_at IS NULL
               UNION SELECT u.display_name || ' ' || g FROM users u JOIN identities i ON i.user_id = u.id,
                            unnest(i.provider_groups) AS g";
    let rows = server.test.texts(sql, &[]).await?;
    Ok(rows.into_iter().flatten().collect())
}

#[tokio::test]
async fn what_is_held_goes_as_it_was_shown() -> Result<()> {
    let mut decided = 0;
    for seed in 0..12 {
        let mut chance = Chance::new(seed);
        let rules = "cooks=a:member:follow bakers=a:admin:follow guests=b:guest:follow";
        let server = Listed::new(rules).await?;
        let mut people = Vec::new();
        for name in NAMES {
            people.push(server.add(name).await?);
        }
        server.all_were_here().await?;
        let all: Vec<_> = people.iter().collect();
        let mut groups = Vec::new();
        for name in GROUPS {
            groups.push(server.group(name, &all).await?);
        }
        let sessions = "WITH new AS (
              INSERT INTO sessions (id, token_sha256, user_id, expires_at)
              SELECT gen_random_uuid(), sha256(convert_to(id::text, 'UTF8')), id, now() + interval '1 day' FROM users
               WHERE display_name <> 'Root' RETURNING id, user_id)
            INSERT INTO sso_sessions (session_id, issuer, subject)
            SELECT n.id, i.issuer, i.subject FROM new n JOIN identities i USING (user_id)";
        server.test.run(sessions, &[]).await?;
        for step in 0..30 {
            server.follow().await?;
            let person = &people[usize::try_from(chance.below(9))?];
            let group = &groups[usize::try_from(chance.below(3))?];
            match chance.below(12) {
                0..=2 => drop(server.change(person, &is_active(false)).await),
                3 => drop(server.change(person, &is_active(true)).await),
                4 => drop(server.members(group, ScimMembers::Are(Vec::new())).await?),
                5..=6 => {
                    let gone = ScimMembers::Remove(vec![person.id]);
                    server.members(group, gone).await?;
                }
                7 => {
                    let back = ScimMembers::Add(vec![person.id]);
                    server.members(group, back).await?;
                }
                // A program at the provider, or an admin here, was faster.
                8 => {
                    let sql =
                        "UPDATE identities SET provider_groups = '{cooks}' WHERE subject = $1";
                    server.test.run(sql, &[&person.subject]).await?;
                }
                9 => {
                    let sql = "UPDATE users SET instance_role = CASE instance_role WHEN 'admin' THEN 'user' ELSE 'admin' END
                                WHERE display_name = $1 OR (display_name = 'Root' AND $1 = 'Ana')";
                    let name = person.name.as_ref().context("no name")?;
                    server.test.run(sql, &[name.as_str()]).await?;
                    let one = "UPDATE users SET instance_role = 'admin' WHERE display_name = 'Root' AND NOT EXISTS
                                 (SELECT 1 FROM users WHERE instance_role = 'admin' AND disabled_at IS NULL)";
                    server.test.run(one, &[]).await?;
                }
                _ => {
                    let shown = server.access().await?;
                    let mut before = has(&server).await?;
                    let yes = (ScimDecision::Apply, shown.held_seen.as_str());
                    let decision = server.db.decide_about_held(&server.root, ISSUER, yes);
                    let done = decision.await;
                    if shown.held.is_empty() || !is_admin(&server).await? {
                        assert!(done.is_err());
                        continue;
                    }
                    done.with_context(|| format!("seed {seed}, step {step}: {shown:?}"))?;
                    for person in &shown.held {
                        let name = person.display_name.as_str();
                        for group in &person.groups {
                            assert!(before.remove(&format!("{name} {group}")));
                        }
                        assert_eq!(
                            person.gone != ScimGone::No,
                            person.account != ScimHeldAccount::Stays
                        );
                        let goes: &[&str] = match person.account {
                            ScimHeldAccount::Stays => &[],
                            ScimHeldAccount::IsSuspended => &["account", "session"],
                            ScimHeldAccount::LosesSessions => &["session"],
                        };
                        for what in goes {
                            before.remove(&format!("{name} {what}"));
                        }
                    }
                    assert_eq!(has(&server).await?, before, "seed {seed}, step {step}");
                    decided += 1;
                }
            }
        }
        server.test.close().await?;
    }
    assert!(decided > 15, "{decided}");
    Ok(())
}

async fn is_admin(server: &Listed) -> Result<bool> {
    let sql = "SELECT 'x' FROM users WHERE display_name = 'Root' AND instance_role = 'admin' AND disabled_at IS NULL";
    Ok(!server.test.texts(sql, &[]).await?.is_empty())
}
