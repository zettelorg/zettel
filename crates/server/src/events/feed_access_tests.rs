//! Who is told that access changed.

use super::*;

#[tokio::test]
async fn a_change_of_access_is_told_to_those_it_concerns() -> Result<()> {
    let rig = Rig::new().await?;
    let event = [WorkspaceEvent::AccessChanged];
    let once = rig.heard(vec![vec![touching(&rig)]]);
    let told = |after| tell(&rig.before, Some(after), &once);
    assert_eq!(told(&rig.before), [], "nothing is different");
    assert_eq!(told(&rig.after), event);

    // Two changes that leave everything as it was. In between, a client may have looked.
    let me = rig.world.a.member.id;
    let of = |list| Readers::Of(vec![rig.id(List::Never), rig.id(list)]);
    for (readers, is_told) in [
        (Readers::People(vec![UserId::generate(), me]), true),
        (Readers::People(vec![UserId::generate()]), false),
        (Readers::People(vec![]), false),
        (Readers::Everyone, true),
        (of(List::Always), true),
        (of(List::Never), false),
    ] {
        for other in [Readers::People(vec![]), readers.clone()] {
            let commits = [other, readers.clone()].map(|r| vec![WorkspaceSignal::AccessChanged(r)]);
            let told = tell(&rig.before, Some(&rig.before), &rig.heard(commits.into()));
            assert_eq!(told == event, is_told, "{readers:?}: {told:?}");
        }
    }
    // Either side of a difference is enough, and that is told anyway.
    for list in [List::BeforeOnly, List::AfterOnly] {
        assert!(rig.before.is_among(&of(list)) || rig.after.is_among(&of(list)));
    }
    rig.test_db.close().await
}

/// The lists stay as they were: an admin can read what a member can.
#[tokio::test]
async fn a_new_role_is_told_to_the_person_and_not_to_a_program_for_one_space() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let member = &rig.world.a.member;
    let program_before = program(&rig, &db, member).await?;
    let promote = "UPDATE memberships SET role = 'admin' WHERE user_id = $1::uuid";
    let id = member.id.0.to_string();
    assert_eq!(rig.test_db.run(promote, &[&id]).await?, 1);
    let person_after = access(&db, &rig.listener).await?;
    assert_eq!(person_after.lists, rig.after.lists);
    let once = rig.heard(vec![vec![touching(&rig)]]);
    let told = tell(&rig.after, Some(&person_after), &once);
    assert_eq!(told, [WorkspaceEvent::AccessChanged]);
    let program_after = program(&rig, &db, member).await?;
    assert_eq!(program_after.scope.shown_role(), WorkspaceRole::Admin);
    assert_eq!(tell(&program_before, Some(&program_after), &once), []);
    rig.test_db.close().await
}

/// Two changes among others are nobody's business.
#[tokio::test]
async fn a_guest_and_a_program_do_not_learn_that_others_share_something() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (a, pages) = (&rig.world.a, &rig.pages);
    let guest = access(&db, &listener(&db, &a.guest, a.id).await?).await?;
    let program = program(&rig, &db, &a.owner).await?;
    let elsewhere = pages.empty.list;
    let two = |readers: Readers| {
        let commit = || vec![WorkspaceSignal::AccessChanged(readers.clone())];
        rig.heard(vec![commit(), commit()])
    };
    for (who, readers) in [
        (&guest, Readers::Everyone),
        (&guest, Readers::People(vec![a.member.id])),
        (&guest, Readers::Of(vec![pages.team.list])),
        (&program, Readers::People(vec![a.member.id])),
        (&program, Readers::Of(vec![elsewhere])),
    ] {
        let told = tell(who, Some(who), &two(readers.clone()));
        assert_eq!(told, [], "{readers:?}");
    }
    rig.test_db.close().await
}

/// A guest knows the tags of what they can read, so these come and go with the access.
#[tokio::test]
async fn a_tag_is_news_to_a_guest_who_can_read_a_page_with_it_in_the_end() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (a, pages) = (&rig.world.a, &rig.pages);
    let listener = listener(&db, &a.guest, a.id).await?;
    let one = access(&db, &listener).await?;
    let user = Grantee::User {
        user_id: a.guest.id,
    };
    let (kept, other) = (pages.extended_list, pages.closed.list);
    Tree::new(&rig.test_db, a)
        .grant(other, user, AccessLevel::View)
        .await?;
    let two = access(&db, &listener).await?;
    let (access_changed, tags) = (WorkspaceEvent::AccessChanged, WorkspaceEvent::TagsChanged);
    for (before, after, list, is_told) in [
        (&one, &two, other, true),
        (&two, &one, other, false),
        (&two, &one, kept, true),
        (&one, &two, pages.team.list, false),
    ] {
        let of_the_tag = || vec![WorkspaceSignal::TagsChanged(vec![list])];
        let of_access = || vec![WorkspaceSignal::AccessChanged(Readers::Everyone)];
        for commits in [
            vec![of_the_tag(), of_access()],
            vec![of_access(), of_the_tag()],
        ] {
            let told = tell(before, Some(after), &rig.heard(commits));
            let expected = is_told.then(|| tags.clone());
            let expected = [access_changed.clone()].into_iter().chain(expected);
            assert_eq!(told, expected.collect::<Vec<_>>(), "{list:?}");
        }
    }
    rig.test_db.close().await
}

/// Nobody can tell whether a change that is announced during a load is in what was loaded.
#[tokio::test]
async fn access_has_to_be_loaded_again_when_it_changes_meanwhile() -> Result<()> {
    let rig = Rig::new().await?;
    let mut backlog = Backlog::default();
    for _ in 0..2 {
        assert!(backlog.is_loaded());
        let commit = rig.commit(vec![touching(&rig)]);
        assert_eq!(rig.listener.hear(&mut backlog, commit), Ok(()));
        assert!(!backlog.is_loaded());
        backlog.is_loading();
    }
    rig.test_db.close().await
}
