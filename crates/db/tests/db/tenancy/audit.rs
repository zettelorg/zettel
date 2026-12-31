//! Reading a workspace's log.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, AuditAction, AuditEntry, AuditEntryId, GroupName, GuestLevel,
    InviteLabel, InviteLifetime, NewGuestInvite, PartOf, PasswordSignIn, SpaceEdit, SpaceName,
    TakeoverReason, TokenScope, UserChange,
};
use zettel_db::Db;
use zettel_db::Scope;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld};

use super::invites::link;
use super::{code, token_scope};
use crate::access::{new_space, person, remove, set};
use crate::support::{run, scope, session, world};

/// Writes `lines` lines to the log of the workspace that `actor` is in, all at the same time.
async fn write(db: &TestDb, actor: &Actor, lines: i32) -> Result<()> {
    let written = sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, at, via)
         SELECT workspace_id, uuidv7(), user_id, 'workspace_renamed', workspace_id, n::text,
                '2026-12-25T15:00:00Z', 'session'
           FROM memberships, generate_series(1, $2) n WHERE user_id = $1",
    )
    .bind(actor.id.0)
    .bind(lines)
    .execute(db.pool())
    .await?;
    assert_eq!(written.rows_affected(), u64::try_from(lines)?);
    Ok(())
}

/// The sizes of all pages, and every entry in the order they were read.
async fn read_all(db: &Db, scope: &Scope) -> Result<(Vec<usize>, Vec<AuditEntryId>)> {
    let (mut sizes, mut ids, mut before) = (Vec::new(), Vec::new(), None);
    loop {
        let page = db.audit(scope, PartOf::behind(before)).await?;
        sizes.push(page.items.len());
        ids.extend(page.items.into_iter().map(|entry| entry.id));
        before = page.next;
        if before.is_none() || sizes.len() > 9 {
            return Ok((sizes, ids));
        }
    }
}

#[tokio::test]
async fn pages_have_no_gaps_and_no_repeats_at_equal_times() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    assert_eq!(read_all(&db, &admin).await?.0, [0]);
    for (more, sizes) in [
        (100, &[100][..]),
        (1, &[100, 1]),
        (99, &[100, 100]),
        (50, &[100, 100, 50]),
    ] {
        write(&test_db, &world.a.admin, more).await?;
        let (read, ids) = read_all(&db, &admin).await?;
        assert_eq!(read, sizes);
        let stored: Vec<uuid::Uuid> =
            sqlx::query_scalar("SELECT id FROM audit_log ORDER BY id DESC")
                .fetch_all(test_db.pool())
                .await?;
        assert_eq!(
            ids,
            stored.into_iter().map(AuditEntryId).collect::<Vec<_>>()
        );
    }
    test_db.close().await
}

/// A line written while somebody turns the pages moves nothing.
#[tokio::test]
async fn new_lines_do_not_shift_the_next_page() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    write(&test_db, &world.a.admin, 101).await?;
    let first = db.audit(&admin, PartOf::default()).await?;
    write(&test_db, &world.a.admin, 5).await?;
    let second = db.audit(&admin, PartOf::behind(first.next)).await?;
    assert_eq!((second.items.len(), second.next), (1, None));
    test_db.close().await
}

#[tokio::test]
async fn a_line_says_who_did_what_to_whom_and_only_admins_of_the_workspace_read_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    write(&test_db, &world.b.admin, 1).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let guest = world.a.guest.id;
    db.remove_member(&admin, guest).await?;
    let page = db.audit(&admin, PartOf::default()).await?;
    let [entry] = page.items.as_slice() else {
        anyhow::bail!("not one line: {page:?}");
    };
    let actor = entry.actor.as_ref().context("nobody did it")?;
    assert_eq!(
        (actor.user_id, actor.display_name.as_str()),
        (world.a.admin.id, "admin-a")
    );
    assert_eq!(entry.action, AuditAction::MemberRemoved);
    assert_eq!(
        (entry.subject.clone(), &entry.detail),
        (Some(guest.0.to_string()), &None)
    );

    // The person has left, and their account is still there.
    assert_eq!(entry.subject_name.as_deref(), Some("guest-a"));

    sqlx::query("UPDATE audit_log SET actor_id = NULL")
        .execute(test_db.pool())
        .await?;
    let page = db.audit(&admin, PartOf::default()).await?;
    assert_eq!(page.items[0].actor, None, "a deleted account");

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let program = token_scope(&test_db, &db, &world.a, &world.a.admin, TokenScope::Write).await?;
    for who in [member, program] {
        let refused = db.audit(&who, PartOf::default()).await;
        assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    }
    test_db.close().await
}

/// Under the name it has now, for as long as it exists.
#[tokio::test]
async fn a_line_names_the_account_or_the_group_it_is_about() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let name = |text: &str| GroupName::try_from(text.to_owned());
    let (guest, group) = (world.a.guest.id, world.a.group);
    db.rename_group(&admin, group, &name("Family")?).await?;
    db.add_group_member(&admin, group, guest).await?;
    db.rename_group(&admin, group, &name("Smiths")?).await?;
    db.revoke_invite(&admin, world.a.invite).await?;
    db.remove_member(&admin, guest).await?;
    // The id of a group of another workspace, which only a bug could write.
    sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, action, subject_id, via)
         VALUES ($1, uuidv7(), 'group_created', $2, 'session')",
    )
    .bind(world.a.id.0)
    .bind(world.b.group.0)
    .execute(test_db.pool())
    .await?;
    let names = async || {
        let page = db.audit(&admin, PartOf::default()).await?;
        let names = page.items.into_iter().map(|entry| entry.subject_name);
        anyhow::Ok(
            names
                .map(|name| name.unwrap_or_default())
                .collect::<Vec<_>>(),
        )
    };
    // Newest first; an invite has no name.
    assert_eq!(
        names().await?,
        ["", "guest-a", "", "Smiths", "guest-a", "Smiths"]
    );

    db.delete_group(&admin, group).await?;
    run(
        test_db.pool(),
        "DELETE FROM users WHERE id = $1",
        &world.a.guest,
    )
    .await?;
    assert_eq!(names().await?, [""; 7], "they are deleted");
    test_db.close().await
}

#[tokio::test]
async fn the_log_of_the_server_names_accounts_too() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = session(&db, &world.instance_admin).await?;
    let admin = root.context("signed in")?.instance_admin();
    let admin = admin.context("an admin")?;
    let (disable, policy) = (UserChange::Disable, PasswordSignIn::Everyone);
    db.change_user(&admin, world.outsider.id, disable, policy)
        .await?;
    let page = db.instance_audit(&admin, PartOf::default()).await?;
    let entry = page.items.first().context("nothing was logged")?;
    assert_eq!(entry.action, AuditAction::UserDisabled);
    assert_eq!(entry.subject_name.as_deref(), Some("Outsider"));
    test_db.close().await
}

/// An admin is no more allowed to know the name of a space than anybody else who cannot open it.
#[tokio::test]
async fn a_space_is_named_only_to_whoever_can_open_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let made = db
        .create_space(&admin, &new_space("Layoffs", None)?)
        .await?;
    let to = SpaceName::try_from("Spring plans".to_owned())?;
    db.edit_space(
        &admin,
        made.id,
        &SpaceEdit {
            name: Some(to),
            ..SpaceEdit::default()
        },
    )
    .await?;
    let guest = person(&world.a.guest);
    db.set_space_grant(&admin, made.id, set(guest, AccessLevel::View))
        .await?;
    let gone = db
        .create_space(&admin, &new_space("Mistake", None)?)
        .await?;
    db.delete_space(&admin, gone.id).await?;

    let lines = async |reader: &Scope| -> Result<Vec<String>> {
        let page = db.audit(reader, PartOf::default()).await?;
        let or_none = |text: Option<String>| text.unwrap_or_else(|| "-".to_owned());
        let line = |entry: AuditEntry| {
            let space = if entry.subject == Some(made.id.0.to_string()) {
                "made"
            } else {
                "-"
            };
            let subject = if entry.subject == Some(gone.id.0.to_string()) {
                "gone"
            } else {
                space
            };
            let actor = entry.actor.map(|actor| actor.user_id == world.a.admin.id);
            assert_eq!(actor, Some(true), "who did it is no secret");
            let words = [or_none(entry.subject_name), or_none(entry.detail)];
            format!(
                "{} {subject} {} {}",
                entry.action.as_str(),
                words[0],
                words[1]
            )
        };
        Ok(page.items.into_iter().map(line).collect())
    };
    let hidden = [
        "space_deleted - - -",
        "space_created - - -",
        "space_access_changed - - -",
        "space_renamed - - -",
        "space_created - - -",
    ];
    assert_eq!(lines(&owner).await?, hidden);
    // Whoever did it knew what it was. What it is called now they are told only while they can open it.
    assert_eq!(
        lines(&admin).await?,
        [
            "space_deleted gone - Mistake",
            "space_created gone - Mistake",
            "space_access_changed made Spring plans -",
            "space_renamed made Spring plans Spring plans",
            "space_created made Spring plans Layoffs",
        ]
    );
    let owner_in = set(person(&world.a.owner), AccessLevel::Full);
    db.set_space_grant(&admin, made.id, owner_in).await?;
    let seen = lines(&owner).await?;
    assert_eq!(seen[0], "space_access_changed made Spring plans -");
    assert_eq!(seen[1..3], hidden[..2]);
    assert_eq!(seen[5], "space_created made Spring plans Layoffs");
    let admin_out = remove(person(&world.a.admin));
    db.set_space_grant(&owner, made.id, admin_out).await?;
    let page = db.audit(&admin, PartOf::default()).await?;
    assert_eq!(page.items[0].subject, None, "the owner did this one");
    assert!(page.items.iter().all(|entry| entry.subject_name.is_none()));
    test_db.close().await
}

/// The reason is written to be read. The list is told to nobody who cannot open what has it.
#[tokio::test]
async fn a_takeover_and_an_invite_to_a_page_do_not_say_of_what() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let new = NewGuestInvite {
        level: GuestLevel::View,
        label: InviteLabel::try_from("Gus".to_owned())?,
        lifetime: InviteLifetime::Week,
    };
    let page = pages.restricted;
    let made = db.create_page_invite(&member, page, &new, &link(1)).await?;
    db.renew_page_invite_link(&member, page, made.id, &link(2))
        .await?;
    db.revoke_page_invite(&member, page, made.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let reason = TakeoverReason::try_from("Nobody is left".to_owned())?;
    db.take_over(&admin, pages.orphaned_list, &reason).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for (reader, list) in [
        (&owner, None),
        (&admin, Some(pages.orphaned_list.0.to_string())),
    ] {
        let mut entries = db.audit(reader, PartOf::default()).await?.items.into_iter();
        let taken = entries.next().context("no line")?;
        assert_eq!(
            (taken.subject, taken.detail.as_deref()),
            (list, Some("Nobody is left"))
        );
        let actions: Vec<_> = entries
            .map(|entry| {
                assert_eq!(
                    (entry.subject, entry.subject_name, entry.detail),
                    (None, None, None)
                );
                assert_eq!(entry.actor.map(|by| by.user_id), Some(world.a.member.id));
                entry.action
            })
            .collect();
        assert_eq!(
            actions,
            [
                AuditAction::PageInviteRevoked,
                AuditAction::PageInviteLinkRenewed,
                AuditAction::PageInviteCreated,
            ]
        );
    }
    test_db.close().await
}
