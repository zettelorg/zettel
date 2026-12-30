//! Clients that do not keep up, and access that changes faster than it can be loaded.

use super::*;

fn changed(rig: &Rig, count: usize) -> Vec<WorkspaceSignal> {
    let list = rig.pages.team.list;
    vec![WorkspaceSignal::Pages(PageSet::Changed {
        before: list,
        after: list,
        page_ids: (0..count).map(|_| PageId::generate()).collect(),
    })]
}

#[tokio::test]
async fn a_client_that_does_not_read_is_dropped_and_delays_nobody() -> Result<()> {
    let rig = Rig::new().await?;
    let slow = &rig.world.a.member;
    let mut slow = rig.open((header::COOKIE, &slow.cookie()), 4096).await?;
    slow.hears(WorkspaceEvent::Ready).await?;
    let mut quick = rig.ready(&rig.world.a.owner).await?;
    // Each of these is about 4 KiB, and the last ones find no room.
    for _ in 0..200 {
        rig.announce(changed(&rig, 100));
        let heard = tokio::time::timeout(Duration::from_secs(2), quick.next()).await;
        let heard = heard.context("the others wait for the slow one")??;
        assert!(matches!(
            heard,
            Heard::Event(WorkspaceEvent::PagesChanged { .. })
        ));
    }
    let mut events = 0;
    let code = loop {
        match slow.next().await? {
            Heard::Event(_) => events += 1,
            Heard::Closed(code) => break code,
            Heard::Lost => anyhow::bail!("it was not told why"),
        }
    };
    assert_eq!(code, 1013);
    assert!(events < 200, "it got all {events} events");
    rig.close().await
}

#[tokio::test]
async fn whoever_missed_commits_is_told_once() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    // Without waiting in between: the socket has its first turn when all of them are there.
    for _ in 0..1100 {
        rig.announce(changed(&rig, 1));
    }
    client.hears(WorkspaceEvent::Resync).await?;
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    client.hears(WorkspaceEvent::WorkspaceChanged).await?;

    rig.announce_all(Committed::Resync);
    client.hears(WorkspaceEvent::Resync).await?;
    rig.announce(vec![WorkspaceSignal::MembersChanged]);
    client.hears(WorkspaceEvent::MembersChanged).await?;
    rig.close().await
}

/// It has to go on from what it can read now, and not from what it could read before.
#[tokio::test]
async fn whoever_missed_that_they_lost_access_is_told_nothing_more() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    rig.change(revoke, &[rig.pages.restricted_list.0]).await?;
    for _ in 0..1100 {
        rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    }
    client.hears(WorkspaceEvent::Resync).await?;
    let on = |list| {
        WorkspaceSignal::Pages(PageSet::Changed {
            before: list,
            after: list,
            page_ids: vec![PageId::generate()],
        })
    };
    rig.announce(vec![on(rig.pages.restricted_list)]);
    rig.announce(vec![WorkspaceSignal::MembersChanged]);
    client.hears(WorkspaceEvent::MembersChanged).await?;
    rig.close().await
}

/// The others need the database as well: other workspaces, and every request.
#[tokio::test]
async fn few_sockets_ask_the_database_at_once() -> Result<()> {
    let rig = Rig::new().await?;
    let mut clients = Vec::new();
    for _ in 0..8 {
        clients.push(rig.ready(&rig.world.a.member).await?);
    }
    assert_eq!(rig.in_line(), 0);
    let meanwhile = async {
        rig.announce(vec![ACCESS_CHANGED]);
        rig.heard().await?;
        let have_a_turn = rig.asking();
        rig.until_locks("access_lists", "false", LOADS_PER_WORKSPACE)
            .await?;
        // Whoever asked without a turn would be missing here. So those that ask are the ones that have a turn,
        // the others wait for theirs, and nobody else comes.
        let in_line = rig.in_line();
        let asking = rig.locks("access_lists", "false").await?;
        rig.release().await?;
        anyhow::Ok((have_a_turn, in_line, asking))
    };
    assert_eq!(
        rig.while_locked("access_lists", meanwhile).await?,
        (LOADS_PER_WORKSPACE, clients.len(), LOADS_PER_WORKSPACE)
    );
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    for client in &mut clients {
        client.hears(WorkspaceEvent::WorkspaceChanged).await?;
    }
    rig.close().await
}

/// What is loaded may be newer than what was announced. A page that was renamed on a list, moved away
/// from it, and only then the client was put on the list: they could read it at no time.
#[tokio::test]
async fn a_client_that_is_behind_learns_no_page_that_it_never_saw() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let (closed, never) = (rig.pages.closed.list, rig.pages.orphaned_list);
    let page = || vec![PageId::generate()];
    let busy = rig.busy().await?;
    // It has to ask the database, and waits.
    rig.announce(vec![ACCESS_CHANGED]);
    rig.heard().await?;
    let page_ids = page();
    for (before, after) in [(closed, closed), (closed, never)] {
        let page_ids = page_ids.clone();
        rig.announce(vec![WorkspaceSignal::Pages(PageSet::Changed {
            before,
            after,
            page_ids,
        })]);
    }
    let grant = "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                 VALUES ($1::uuid, $2::uuid, $3::uuid, 10)";
    let ids = [rig.world.a.id.0, closed.0, rig.world.a.member.id.0];
    rig.change(grant, &ids).await?;
    rig.announce(vec![ACCESS_CHANGED]);
    drop(busy);

    client.hears(WorkspaceEvent::AccessChanged).await?;
    // From here on, the list is one of theirs.
    let page_ids = page();
    rig.announce(vec![WorkspaceSignal::Pages(PageSet::Appeared {
        after: closed,
        page_ids: page_ids.clone(),
    })]);
    let appeared = WorkspaceEvent::PagesChanged { page_ids };
    client.hears(appeared).await?;
    rig.close().await
}
