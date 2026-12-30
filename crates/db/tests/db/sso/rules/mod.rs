//! Rules about groups of the provider that admins of the server set in the browser. What a rule gives and takes is in
//! `follow.rs` and `fills.rs`: these are the same rules from another place.

mod chance;

use anyhow::{Context as _, Result};
use serde_json::json;
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, NewWorkspace, SsoRuleEdit, SsoRuleOutcome, SsoRulePlace, SsoRulePreview,
    SsoRuleStanding, UserId,
};
use zettel_db::sso::{GroupRules, KnownGroups};
use zettel_db::{Db, InstanceAdmin};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, World};

use crate::support::{connect_everybody, group_rules, refused_as, session, world};

struct Server {
    test: TestDb,
    world: World,
    db: Db,
    root: InstanceAdmin,
    /// `ZETTEL_OIDC_WORKSPACES`.
    settings: Vec<zettel_api::GroupRule>,
    /// `ZETTEL_OIDC_GROUPS`.
    fills: Vec<zettel_api::GroupFill>,
}

impl Server {
    async fn new(settings: &str) -> Result<Self> {
        let (test, world, db) = world().await?;
        connect_everybody(&test).await?;
        let root = session(&db, &world.instance_admin).await?;
        Ok(Self {
            root: root
                .and_then(|it| it.instance_admin())
                .context("an admin")?,
            settings: group_rules(settings)?,
            fills: Vec::new(),
            test,
            world,
            db,
        })
    }

    fn settings(&self) -> GroupRules<'_> {
        GroupRules {
            issuer: ISSUER,
            workspaces: &self.settings,
            groups: &self.fills,
        }
    }

    /// What the provider said last about somebody.
    async fn in_groups(&self, who: &Actor, groups: &[&str]) -> Result<()> {
        let sql = "UPDATE identities SET provider_groups = string_to_array($2, ',') WHERE user_id = $1::uuid";
        self.test
            .run(sql, &[&who.id.0.to_string(), &groups.join(",")])
            .await?;
        Ok(())
    }

    /// They sign in, or are asked about.
    async fn follow(&self, who: UserId, groups: &[&str]) -> Result<()> {
        // Whoever hears of other groups writes them down before the rules are looked at.
        let said = "UPDATE identities SET provider_groups = string_to_array($2, ',') WHERE user_id = $1::uuid";
        self.test
            .run(said, &[&who.0.to_string(), &groups.join(",")])
            .await?;
        let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
        let all = self.db.sso_rules_with(self.settings()).await?;
        self.db
            .follow_groups(who, all.rules(), KnownGroups::new(&groups))
            .await?;
        Ok(())
    }

    async fn preview(&self, edit: &SsoRuleEdit) -> Result<SsoRulePreview, zettel_db::DbError> {
        self.db
            .preview_sso_rules(&self.root, self.settings(), edit)
            .await
    }

    /// Looks, and says yes.
    async fn set(&self, edit: &SsoRuleEdit) -> Result<SsoRulePreview> {
        let shown = self.preview(edit).await?;
        self.db
            .change_sso_rules(&self.root, self.settings(), edit, &shown.seen)
            .await?;
        Ok(shown)
    }

    async fn rules(&self) -> Result<Vec<zettel_api::StoredSsoRule>> {
        Ok(self
            .db
            .stored_sso_rules(&self.root, self.settings())
            .await?)
    }

    /// The only rule there is.
    async fn id(&self) -> Result<String> {
        let rule = self.rules().await?.pop().context("no rule")?;
        Ok(rule.id.0.to_string())
    }

    async fn log(&self) -> Result<Vec<String>> {
        let sql = "SELECT concat_ws(' ', action, detail) FROM instance_audit_log
                    WHERE action LIKE 'sso_rule%' OR action = 'workspace_created' ORDER BY id";
        let log = self.test.texts(sql, &[]).await?;
        Ok(log.into_iter().flatten().collect())
    }
}

fn joins(group: &str, workspace: &str, role: &str, effect: &str) -> Result<SsoRuleEdit> {
    let rule = json!({ "gives": "workspace", "group": group, "workspace": workspace, "role": role,
                       "effect": effect, "make": null });
    Ok(serde_json::from_value(
        json!({ "edit": "add", "rule": rule }),
    )?)
}

fn fills(group: &str, workspace: &str, fills: &str) -> Result<SsoRuleEdit> {
    let rule = json!({ "gives": "group", "group": group, "workspace": workspace, "fills": fills });
    Ok(serde_json::from_value(
        json!({ "edit": "add", "rule": rule }),
    )?)
}

fn makes(group: &str, workspace: &str, name: &str) -> Result<SsoRuleEdit> {
    let rule = json!({ "gives": "workspace", "group": group, "workspace": workspace, "role": "member",
                       "effect": "follow", "make": name });
    Ok(serde_json::from_value(
        json!({ "edit": "add", "rule": rule }),
    )?)
}

fn change(id: &str, role: &str, effect: &str) -> Result<SsoRuleEdit> {
    let edit = json!({ "edit": "change", "rule_id": id, "role": role, "effect": effect });
    Ok(serde_json::from_value(edit)?)
}

fn remove(id: &str) -> Result<SsoRuleEdit> {
    Ok(serde_json::from_value(
        json!({ "edit": "remove", "rule_id": id }),
    )?)
}

/// `name: outcome`, as it was shown.
fn shown(preview: &SsoRulePreview) -> Vec<String> {
    let effects = preview.effects.iter().map(|effect| {
        let what = match &effect.outcome {
            SsoRuleOutcome::Joins { role } => format!("joins as {}", role.as_str()),
            SsoRuleOutcome::GetsRole { from, to } => {
                format!("{} to {}", from.as_str(), to.as_str())
            }
            SsoRuleOutcome::Leaves => "leaves".to_owned(),
            SsoRuleOutcome::JoinsGroup { group } => format!("joins {}", group.as_str()),
            SsoRuleOutcome::LeavesGroup { group } => format!("leaves {}", group.as_str()),
        };
        format!("{}: {what}", effect.display_name.as_str())
    });
    effects.collect()
}

/// Where everybody stands, by name.
async fn stands(server: &Server) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', w.slug, u.display_name, m.role, (
                        SELECT string_agg(g.name, ',' ORDER BY g.name) FROM group_members gm
                          JOIN groups g ON g.id = gm.group_id
                         WHERE gm.workspace_id = w.id AND gm.user_id = u.id))
                 FROM memberships m JOIN users u ON u.id = m.user_id
                 JOIN workspaces w ON w.id = m.workspace_id AND w.deleted_at IS NULL ORDER BY 1";
    let rows = server.test.texts(sql, &[]).await?;
    Ok(rows.into_iter().flatten().collect())
}

/// The point of a preview. With the yes everybody gets and loses exactly what was shown, and nobody else does.
#[tokio::test]
async fn what_was_shown_is_what_happens() -> Result<()> {
    let server = Server::new("staff=b:guest").await?;
    let (outsider, member, guest) = (
        &server.world.outsider,
        &server.world.a.member,
        &server.world.a.guest,
    );
    let everybody: [(&Actor, &[&str]); 3] = [
        (outsider, &["family", "staff"]),
        (member, &["family", "parents"]),
        (guest, &["others"]),
    ];
    for (who, groups) in everybody {
        server.in_groups(who, groups).await?;
        server.follow(who.id, groups).await?;
    }
    let mut before = stands(&server).await?;

    let mut told = Vec::new();
    for step in 0..6 {
        let edit = match step {
            0 => joins("family", "a", "member", "follow")?,
            1 => fills("family", "a", "Friends")?,
            2 => joins("others", "a", "admin", "follow")?,
            3 => {
                let rules = server.rules().await?;
                let first = rules
                    .iter()
                    .find(|it| it.rule.to_string().contains("member"));
                change(
                    &first.context("no rule")?.id.0.to_string(),
                    "guest",
                    "follow",
                )?
            }
            4 => {
                let rules = server.rules().await?;
                let fills = rules
                    .iter()
                    .find(|it| it.rule.to_string().contains("Friends"));
                remove(&fills.context("no rule")?.id.0.to_string())?
            }
            _ => joins("nobody", "a", "admin", "follow")?,
        };
        let preview = server.set(&edit).await?;
        let after = stands(&server).await?;
        for (who, groups) in everybody {
            server.follow(who.id, groups).await?;
        }
        assert_eq!(
            stands(&server).await?,
            after,
            "{step}: nothing is left to do"
        );
        let changed: Vec<&String> = after.iter().filter(|it| !before.contains(it)).collect();
        assert_eq!(changed.len(), preview.effects.len(), "{step}: {changed:?}");
        told.push(shown(&preview));
        before = after;
    }
    assert_eq!(
        told,
        [
            vec!["Outsider: joins as member"],
            vec!["Outsider: joins Friends"],
            vec![],
            vec!["Outsider: member to guest"],
            vec![],
            vec![],
        ],
        "whoever was there before the rules is left alone"
    );
    server.test.close().await
}

/// A rule for everybody in the settings had let him in, and one in the browser takes the place of nothing.
#[tokio::test]
async fn whoever_loses_something_is_shown_first() -> Result<()> {
    let server = Server::new("").await?;
    let (cy, dee) = (&server.world.outsider, &server.world.b.member);
    let staff = joins("staff", "a", "member", "follow")?;
    server.set(&staff).await?;
    server.follow(cy.id, &["staff"]).await?;
    // They have left the group since, and nobody has asked about it.
    server.in_groups(cy, &["family"]).await?;
    server.in_groups(dee, &["family"]).await?;
    let edit = joins("family", "a", "guest", "follow")?;
    let preview = server.preview(&edit).await?;
    let mut shown = shown(&preview);
    assert_eq!(shown.remove(0), "Outsider: member to guest");
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].ends_with("joins as guest"));
    assert_eq!(preview.place, SsoRulePlace::There);
    assert!(preview.unknown > 0, "the others were never asked about");
    server.test.close().await
}

/// A rule for everybody is also for whoever has groups that nobody knows, and lets them in at once.
#[tokio::test]
async fn a_rule_for_everybody_is_for_those_too_whose_groups_nobody_knows() -> Result<()> {
    let server = Server::new("").await?;
    let edit = joins("*", "a", "guest", "follow")?;
    let preview = server.set(&edit).await?;
    let mut told = shown(&preview);
    told.sort();
    assert!(told.contains(&"Outsider: joins as guest".to_owned()));
    assert!(
        told.iter().all(|it| it.ends_with("joins as guest")),
        "{told:?}"
    );
    assert_eq!(preview.unknown, 0, "nothing is left to find out about them");
    let who_is_there = stands(&server).await?;
    assert!(who_is_there.contains(&"a Outsider guest".to_owned()));
    let other = server
        .preview(&joins("staff", "a", "admin", "follow")?)
        .await?;
    assert!(other.unknown > 0 && other.effects.is_empty());
    server.test.close().await
}

/// The settings have named the workspace all along, and it is made now: whoever they are for comes in as well.
#[tokio::test]
async fn whoever_waited_for_the_workspace_is_shown_when_it_is_made() -> Result<()> {
    let server = Server::new("staff=smith-family:guest").await?;
    let (cy, dee) = (&server.world.outsider, &server.world.b.member);
    server.in_groups(cy, &["family"]).await?;
    server.in_groups(dee, &["staff"]).await?;
    let preview = server
        .set(&makes("family", "smith-family", "The Smiths")?)
        .await?;
    let mut told = shown(&preview);
    told.sort();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].ends_with("joins as member") || told[1].ends_with("joins as member"));
    let there = stands(&server).await?;
    let there = there.iter().filter(|it| it.starts_with("smith"));
    assert_eq!(there.count(), 3, "with whoever made it");
    server.test.close().await
}

/// Between the look and the yes somebody else has come into the group.
#[tokio::test]
async fn a_yes_is_for_what_was_shown_and_nothing_else() -> Result<()> {
    let server = Server::new("").await?;
    let edit = joins("family", "a", "admin", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let cy = &server.world.outsider;
    server.in_groups(cy, &["family"]).await?;
    let settings = server.settings();
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &edit, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    let other = joins("family", "a", "guest", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &other, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    assert_eq!(server.rules().await?, []);
    assert_eq!(server.log().await?, Vec::<String>::new());
    assert_eq!(
        shown(&server.set(&edit).await?),
        ["Outsider: joins as admin"]
    );
    server.test.close().await
}

#[tokio::test]
async fn a_rule_makes_its_workspace_for_whoever_sets_it() -> Result<()> {
    let server = Server::new("").await?;
    let cy = &server.world.outsider;
    server.in_groups(cy, &["family"]).await?;
    // Also if the admin is in the group: they own it, and no rule changes that.
    server
        .in_groups(&server.world.instance_admin, &["family"])
        .await?;
    let taken = server.preview(&makes("family", "a", "Family")?).await;
    assert_eq!(refused_as(taken), Some(ApiErrorCode::SlugTaken));

    let edit = makes("family", "smith-family", "The Smiths")?;
    let preview = server.set(&edit).await?;
    assert_eq!(preview.place, SsoRulePlace::WillBeMade);
    assert_eq!(shown(&preview), ["Outsider: joins as member"]);
    for who in [cy, &server.world.instance_admin] {
        server.follow(who.id, &["family"]).await?;
    }
    let made: Vec<String> = stands(&server).await?;
    let made: Vec<&String> = made.iter().filter(|it| it.starts_with("smith")).collect();
    assert_eq!(
        made,
        ["smith-family Outsider member", "smith-family Root owner"]
    );
    assert_eq!(
        server.log().await?,
        [
            "sso_rule_added family=smith-family:member:follow",
            "workspace_created The Smiths",
            "sso_rule_applied joined smith-family as member, by the rule family=smith-family:member:follow",
        ]
    );
    server.test.close().await
}

/// The settings are for whoever has the machine, and have the last word.
#[tokio::test]
async fn a_rule_in_the_settings_counts_first() -> Result<()> {
    let mut server = Server::new("").await?;
    server
        .set(&joins("family", "a", "admin", "follow")?)
        .await?;
    let again = server.preview(&joins("family", "a", "guest", "add")?).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::Conflict));
    server.settings = group_rules("family=a:guest")?;
    let standing: Vec<_> = server.rules().await?.iter().map(|it| it.standing).collect();
    assert_eq!(standing, [SsoRuleStanding::Overruled]);
    let cy = &server.world.outsider;
    server.follow(cy.id, &["family"]).await?;
    assert!(
        stands(&server)
            .await?
            .contains(&"a Outsider guest".to_owned())
    );
    let same = server
        .preview(&joins("family", "a", "admin", "follow")?)
        .await;
    assert_eq!(refused_as(same), Some(ApiErrorCode::Conflict));
    server.test.close().await
}

/// As for a rule in the settings: what it gave stays, and the group is changed by hand again.
#[tokio::test]
async fn a_rule_that_is_taken_away_leaves_what_it_gave() -> Result<()> {
    let server = Server::new("").await?;
    let cy = &server.world.outsider;
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    server.follow(cy.id, &["family"]).await?;
    server.in_groups(cy, &["family"]).await?;
    let before = stands(&server).await?;
    let gone = server.set(&remove(&server.id().await?)?).await?;
    assert_eq!(shown(&gone), Vec::<String>::new());
    server.follow(cy.id, &["others"]).await?;
    assert_eq!(stands(&server).await?, before);
    let unknown = remove("00000000-0000-7000-8000-000000000000")?;
    let unknown = server.preview(&unknown).await;
    assert_eq!(refused_as(unknown), Some(ApiErrorCode::NotFound));

    server.set(&fills("family", "a", "Friends")?).await?;
    let filled = "SELECT group_name FROM sso_group_rules";
    assert_eq!(server.test.texts(filled, &[]).await?.len(), 1);
    let role = change(&server.id().await?, "guest", "add")?;
    assert_eq!(
        refused_as(server.preview(&role).await),
        Some(ApiErrorCode::NotFound),
        "it gives no role"
    );
    server.set(&remove(&server.id().await?)?).await?;
    assert_eq!(server.test.texts(filled, &[]).await?.len(), 0);
    server.test.close().await
}

#[tokio::test]
async fn a_rule_says_when_it_leads_nowhere() -> Result<()> {
    let server = Server::new("").await?;
    for (edit, place, standing) in [
        (
            joins("family", "nowhere", "member", "add")?,
            SsoRulePlace::NoWorkspace,
            SsoRuleStanding::NoWorkspace,
        ),
        (
            fills("family", "a", "Nobody")?,
            SsoRulePlace::NoGroup,
            SsoRuleStanding::NoGroup,
        ),
        (
            fills("family", "a", "Friends")?,
            SsoRulePlace::There,
            SsoRuleStanding::Counts,
        ),
    ] {
        assert_eq!(server.set(&edit).await?.place, place);
        let rule = server.rules().await?.pop().context("no rule")?;
        assert_eq!(rule.standing, standing);
        server.set(&remove(&rule.id.0.to_string())?).await?;
    }
    server.test.close().await
}

/// Otherwise whoever makes it first gets everybody in the group, and what they write.
#[tokio::test]
async fn the_address_of_a_rule_is_for_admins_alone() -> Result<()> {
    let server = Server::new("").await?;
    server
        .set(&joins("family", "smith-family", "member", "follow")?)
        .await?;
    let new = NewWorkspace {
        name: "Mine now".to_owned().try_into()?,
        slug: "smith-family".to_owned().try_into()?,
    };
    let owner = session(&server.db, &server.world.a.owner).await?;
    let owner = owner.context("signed out")?;
    let let_in = "UPDATE users SET let_in = 'as_member'";
    server.test.run(let_in, &[]).await?;
    let made = server.db.create_workspace(&owner, &new).await;
    assert_eq!(refused_as(made), Some(ApiErrorCode::SlugTaken));
    let root = session(&server.db, &server.world.instance_admin).await?;
    let root = root.context("signed out")?;
    server.db.create_workspace(&root, &new).await?;
    server.test.close().await
}

/// Two admins say yes at the same moment, each to what they were shown.
#[tokio::test]
async fn two_admins_take_turns() -> Result<()> {
    let server = Server::new("").await?;
    let edit = joins("family", "a", "member", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let mut both = JoinSet::new();
    for _ in 0..2 {
        let (db, root) = (server.db.clone(), server.root.clone());
        let (edit, seen) = (edit.clone(), seen.clone());
        both.spawn(async move {
            let settings = GroupRules {
                issuer: ISSUER,
                workspaces: &[],
                groups: &[],
            };
            db.change_sso_rules(&root, settings, &edit, &seen).await
        });
    }
    let mut refused = Vec::new();
    while let Some(done) = both.join_next().await {
        refused.push(refused_as(done?));
    }
    refused.sort_by_key(Option::is_some);
    assert_eq!(refused, [None, Some(ApiErrorCode::Conflict)]);
    assert_eq!(server.rules().await?.len(), 1);

    // And whoever is no admin any more says nothing.
    let demote = "UPDATE users SET instance_role = 'user' WHERE id = $1::uuid";
    let root = server.world.instance_admin.id.0.to_string();
    server.test.run(demote, &[&root]).await?;
    let edit = remove(&server.id().await?)?;
    let seen = server.preview(&edit).await?.seen;
    let settings = server.settings();
    let late = server
        .db
        .change_sso_rules(&server.root, settings, &edit, &seen);
    assert_eq!(refused_as(late.await), Some(ApiErrorCode::Forbidden));
    server.test.close().await
}

/// What is newer at the provider than what was known here counts within minutes.
#[tokio::test]
async fn a_change_has_everybody_asked_about() -> Result<()> {
    let server = Server::new("").await?;
    let give = "INSERT INTO sso_refresh_tokens (issuer, subject, id, sealed)
                SELECT issuer, subject, gen_random_uuid(), 'token' FROM identities";
    server.test.run(give, &[]).await?;
    assert_eq!(server.db.ask_about(ISSUER).await?, None);
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    assert!(server.db.ask_about(ISSUER).await?.is_some());
    let due = "SELECT subject FROM sso_refresh_tokens WHERE next_at <= now()";
    let all = "SELECT subject FROM sso_refresh_tokens";
    let (due, all) = (
        server.test.texts(due, &[]).await?.len(),
        server.test.texts(all, &[]).await?.len(),
    );
    assert_eq!(due, all);
    server.test.close().await
}

/// More would hold the lock of the workspace for too long. The settings bring people in one by one.
#[tokio::test]
async fn a_change_is_for_five_hundred_things_at_most() -> Result<()> {
    let server = Server::new("").await?;
    let more = "WITH new AS (
                    INSERT INTO users (id, email, display_name, let_in)
                    SELECT gen_random_uuid(), 'new-' || n || '@example.org', 'New ' || n, 'by_provider'
                      FROM generate_series(1, 501) AS n RETURNING id, email)
                INSERT INTO identities (issuer, subject, user_id, provider_groups)
                SELECT $1, email, id, '{family}' FROM new";
    server.test.run(more, &[ISSUER]).await?;
    let edit = joins("family", "a", "member", "follow")?;
    let too_many = server.preview(&edit).await;
    assert_eq!(refused_as(too_many), Some(ApiErrorCode::Conflict));
    let one = "UPDATE identities SET provider_groups = NULL WHERE subject = 'new-7@example.org'";
    server.test.run(one, &[]).await?;
    let shown = server.set(&edit).await?;
    assert_eq!((shown.effect_count, shown.effects.len()), (500, 200));
    let there = "SELECT 'x' FROM memberships m JOIN identities i USING (user_id) WHERE i.subject LIKE 'new-%'";
    assert_eq!(server.test.texts(there, &[]).await?.len(), 500);
    server.test.close().await
}

/// The rule that is taken away does nothing by it, so what it does looks the same. But it is another rule by then.
#[tokio::test]
async fn a_yes_is_for_the_rule_as_it_was_shown() -> Result<()> {
    let server = Server::new("").await?;
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    let id = server.id().await?;
    let gone = remove(&id)?;
    let seen = server.preview(&gone).await?.seen;
    server.set(&change(&id, "admin", "add")?).await?;
    let settings = server.settings();
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &gone, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    assert_eq!(server.rules().await?.len(), 1);
    server.test.close().await
}

/// Somebody is looked at with the rules of a moment ago, and an admin has changed them since. What the older ones say is
/// not what stays.
#[tokio::test]
async fn whoever_is_looked_at_by_older_rules_is_looked_at_once_more() -> Result<()> {
    let server = Server::new("").await?;
    let older = server.db.sso_rules_with(server.settings()).await?;
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    let cy = &server.world.outsider;
    server.in_groups(cy, &["family"]).await?;
    let groups = ["family".to_owned()];
    let known = KnownGroups::new(&groups);
    let rules = (server.settings(), &older);
    server.db.follow_all_rules(cy.id, rules, known).await?;
    let there = stands(&server).await?;
    assert!(there.contains(&"a Outsider member".to_owned()));
    server.test.close().await
}
