//! Groups of a workspace that groups of the provider fill.

use anyhow::Result;
use zettel_api::{
    AfterGroup, ApiErrorCode, Group, GroupFill, GroupFilling, GroupName, PasswordSignIn, UserId,
};
use zettel_db::Db;
use zettel_db::sso::{GroupRules, KnownGroups, Provider, Unknown};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{ISSUER, World};

use crate::support::{connect_everybody, group_rules, scope, world};
use crate::tenancy::{announced, code, log, people_changed};

/// The two workspaces, with everybody connected to the provider.
async fn connected_world() -> Result<(TestDb, World, Db)> {
    let (test_db, world, db) = world().await?;
    connect_everybody(&test_db).await?;
    Ok((test_db, world, db))
}

/// `parents=a:Friends`, as in the settings.
fn fills(list: &[&str]) -> Result<Vec<GroupFill>> {
    let fill = |text: &&str| {
        let (group, place) = text.split_once('=').unwrap_or_default();
        let (workspace, fills) = place.split_once(':').unwrap_or_default();
        anyhow::Ok(GroupFill {
            group: group.to_owned(),
            workspace: workspace.to_owned().try_into()?,
            fills: fills.to_owned().try_into()?,
        })
    };
    list.iter().map(fill).collect()
}

/// The server starts with these rules.
async fn start(db: &Db, fills: &[GroupFill]) -> Result<()> {
    let provider = Provider {
        issuer: ISSUER,
        admin_group: None,
        fills,
        is_asked_again: false,
    };
    let everyone = PasswordSignIn::Everyone;
    db.settle_sso(Some(provider), everyone).await?;
    Ok(())
}

async fn signs_in(
    db: &Db,
    user: UserId,
    (joins, fills): (&str, &[GroupFill]),
    groups: &[&str],
) -> Result<Unknown> {
    let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
    let rules = GroupRules {
        issuer: ISSUER,
        workspaces: &group_rules(joins)?,
        groups: fills,
    };
    let known = KnownGroups::new(&groups);
    Ok(db.follow_groups(user, rules, known).await?)
}

/// Who is in which group of workspace A, and because of what.
async fn seats(test_db: &TestDb) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', g.name || ':', u.display_name, 'by ' || m.provider_group)
                 FROM group_members m JOIN groups g ON g.id = m.group_id
                 JOIN users u ON u.id = m.user_id JOIN workspaces w ON w.id = m.workspace_id
                WHERE w.slug = 'a' ORDER BY 1";
    Ok(test_db
        .texts(sql, &[])
        .await?
        .into_iter()
        .flatten()
        .collect())
}

#[tokio::test]
async fn a_group_is_filled_and_followed() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let guest = world.a.guest.id;
    let fills = fills(&["parents=a:Friends", "kids=a:Friends", "kids=a:Nobody"])?;
    let mut signals = db.signals();
    // `member-a` was put in by hand.
    let hand = "Friends: member-a";
    for (groups, expected, told) in [
        (&["Parents", "parents "][..], &[hand][..], 0),
        (&["parents"], &["Friends: guest-a by parents", hand], 1),
        (&["parents"], &["Friends: guest-a by parents", hand], 0),
        (&["kids"], &["Friends: guest-a by parents", hand], 0),
        (&[], &["Friends: guest-a by parents", hand], 0),
        (&["others"], &[hand], 1),
        (&["kids"], &["Friends: guest-a by kids", hand], 1),
    ] {
        let unknown = signs_in(&db, guest, ("", &fills), groups).await?;
        assert_eq!(unknown.groups, fills[2..], "nobody has made it");
        assert_eq!(seats(&test_db).await?, expected, "{groups:?}");
        let changed = people_changed(world.a.id, guest);
        assert_eq!(announced(&mut signals), vec![changed; told], "{groups:?}");
    }
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "group_member_added_by_group parents=a:Friends",
            "group_member_removed_by_group parents=a:Friends",
            "group_member_added_by_group kids=a:Friends",
        ]
    );

    // By hand is by hand, wherever they are.
    for groups in [&["others"][..], &["parents"]] {
        signs_in(&db, world.a.member.id, ("", &fills), groups).await?;
        assert!(seats(&test_db).await?.contains(&hand.to_owned()));
    }
    // It lets nobody into the workspace.
    signs_in(&db, world.outsider.id, ("", &fills), &["parents"]).await?;
    assert_eq!(seats(&test_db).await?.len(), 2);
    test_db.close().await
}

/// Joining, the role and the groups are one change, and so is leaving.
#[tokio::test]
async fn whoever_joins_by_a_group_is_in_its_group_at_once() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let fills = fills(&["parents=a:Friends"])?;
    let rules = ("family=a:member:follow parents=a:admin:follow", &fills[..]);
    let cy = world.outsider.id;
    let mut signals = db.signals();
    for (groups, is_in) in [
        (&["family", "parents"][..], true),
        (&["family"], false),
        (&["parents"], true),
        (&["others"], false),
        (&["parents"], true),
    ] {
        signs_in(&db, cy, rules, groups).await?;
        let seat = "Friends: Outsider by parents".to_owned();
        assert_eq!(seats(&test_db).await?.contains(&seat), is_in, "{groups:?}");
        assert_eq!(announced(&mut signals).len(), 1, "{groups:?}");
    }
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "member_joined_by_group admin (parents=a:admin:follow)",
            "group_member_added_by_group parents=a:Friends",
            "member_role_changed_by_group admin → member (family=a:member:follow)",
            "group_member_removed_by_group parents=a:Friends",
            "member_role_changed_by_group member → admin (parents=a:admin:follow)",
            "group_member_added_by_group parents=a:Friends",
            "member_removed_by_group parents=a:admin:follow",
            "member_joined_by_group admin (parents=a:admin:follow)",
            "group_member_added_by_group parents=a:Friends",
        ]
    );
    test_db.close().await
}

/// Any rule that is left gives the place. When none does, it is gone at the next sign-in.
#[tokio::test]
async fn one_of_two_rules_for_a_group_is_deleted() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let two = fills(&["parents=a:Friends", "kids=a:Friends"])?;
    let (both, only) = (world.a.guest.id, world.a.admin.id);
    signs_in(&db, both, ("", &two), &["parents", "kids"]).await?;
    signs_in(&db, only, ("", &two), &["parents"]).await?;
    let left = &two[1..];
    start(&db, left).await?;
    assert_eq!(seats(&test_db).await?.len(), 3, "until they sign in");
    signs_in(&db, both, ("", left), &["parents", "kids"]).await?;
    signs_in(&db, only, ("", left), &["parents"]).await?;
    let by_parents = "Friends: guest-a by parents";
    assert_eq!(seats(&test_db).await?, [by_parents, "Friends: member-a"]);
    // Without any rule nothing is taken away.
    signs_in(&db, both, ("", &[]), &["others"]).await?;
    assert_eq!(seats(&test_db).await?.len(), 2);
    test_db.close().await
}

async fn friends(db: &Db, world: &World) -> Result<Group> {
    let admin = scope(db, &world.a.admin, world.a.id).await?;
    let mut groups = db.groups(&admin).await?;
    groups.retain(|group| group.id == world.a.group);
    groups.pop().ok_or_else(|| anyhow::anyhow!("it is gone"))
}

#[tokio::test]
async fn a_filled_group_cannot_be_changed_by_hand() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let (group, member, guest) = (world.a.group, world.a.member.id, world.a.guest.id);
    let name = |text: &str| GroupName::try_from(text.to_owned());
    // The same letters in another size are another name, and so is the group of another workspace.
    for other in [
        &["parents=a:friends"][..],
        &["parents=b:Friends"],
        &["parents=nowhere:Friends"],
        &[],
    ] {
        start(&db, &fills(other)?).await?;
        assert_eq!(
            friends(&db, &world).await?.filling,
            GroupFilling::People,
            "{other:?}"
        );
    }

    let rule = fills(&["parents=a:Friends"])?;
    start(&db, &rule).await?;
    signs_in(&db, guest, ("", &rule), &["parents"]).await?;
    let by_hand = |by_hand_ids| GroupFilling::Provider { by_hand_ids };
    assert_eq!(friends(&db, &world).await?.filling, by_hand(vec![member]));
    let before = log(&test_db, world.a.id).await?;
    let conflict = Some(ApiErrorCode::Conflict);
    let owner = world.a.owner.id;
    assert_eq!(
        code(db.rename_group(&admin, group, &name("Others")?).await),
        conflict
    );
    assert_eq!(code(db.delete_group(&admin, group).await), conflict);
    assert_eq!(
        code(db.add_group_member(&admin, group, owner).await),
        conflict
    );
    assert_eq!(log(&test_db, world.a.id).await?, before);
    // Taking out works, for whoever a rule had put in and for the others.
    for (user, left) in [(guest, vec![member]), (member, vec![])] {
        let next = db.remove_group_member(&admin, group, user).await?;
        assert_eq!(next, AfterGroup::MayComeBack);
        let now = friends(&db, &world).await?;
        assert_eq!((now.member_ids, now.filling), (left.clone(), by_hand(left)));
    }
    // Whoever is still in the group of the provider is back when they sign in.
    signs_in(&db, guest, ("", &rule), &["others"]).await?;
    assert_eq!(friends(&db, &world).await?.member_ids, []);
    signs_in(&db, guest, ("", &rule), &["parents"]).await?;
    assert_eq!(friends(&db, &world).await?.member_ids, [guest]);

    // One that is made with the name of a rule is its group from the beginning.
    let rules = fills(&["parents=a:Friends", "kids=a:Kids"])?;
    start(&db, &rules).await?;
    let made = db.create_group(&admin, &name("Work")?).await?;
    assert_eq!(made.filling, GroupFilling::People);
    let renamed = db.rename_group(&admin, made.id, &name("Kids")?).await?;
    assert_eq!(renamed.filling, by_hand(vec![]));
    assert_eq!(code(db.delete_group(&admin, made.id).await), conflict);

    // Without the rule it is like any other, and whoever is in it stays.
    start(&db, &[]).await?;
    assert_eq!(friends(&db, &world).await?.member_ids, [guest]);
    let next = db.remove_group_member(&admin, group, guest).await?;
    assert_eq!(next, AfterGroup::StaysOut);
    db.delete_group(&admin, group).await?;
    test_db.close().await
}
