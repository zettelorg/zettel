//! What somebody has just changed, for their next search.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::Result;
use zettel_api::{NewPlace, PageEdit, PageId, PageTitle, RestrictKeep};
use zettel_db::Scope;

use crate::tree::support::Stage;

fn only(page: PageId) -> HashSet<PageId> {
    HashSet::from([page])
}

/// A program acts for the member too, and what each of the two has changed is nothing for the other to wait for.
#[tokio::test]
async fn a_change_is_known_to_whoever_made_it_where_they_can_open_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member) = (&stage.db, &stage.member);
    let (team, private) = (&stage.pages.team, &stage.pages.private);
    let own = async |who: &Scope| {
        let unread = db.own_changes(who).await?;
        anyhow::Ok(unread.awaited(Duration::MAX))
    };
    let read = |page| db.have_settled(stage.world.a.id, &[page], db.mark());
    assert_eq!(own(member).await?, HashSet::new());

    let page = stage
        .create(member, NewPlace::last_in(team.top()), "New")
        .await?;
    let page = page.node.id;
    assert_eq!(own(member).await?, only(page));
    assert_eq!(own(&stage.owner).await?, HashSet::new());
    let here = stage.program_for(team.id).await?;
    let elsewhere = stage.program_for(private.id).await?;
    assert_eq!(own(&here).await?, HashSet::new());
    let theirs = stage
        .create(&here, NewPlace::last_in(team.top()), "By a program")
        .await?;
    let theirs = theirs.node.id;
    assert_eq!(own(&here).await?, only(theirs));
    assert_eq!(own(&elsewhere).await?, HashSet::new());
    assert_eq!(own(member).await?, only(page));
    read(page);
    assert_eq!(own(member).await?, HashSet::new());
    assert_eq!(own(&here).await?, only(theirs));
    // Nobody can open it any more but the owner, who has changed that.
    let keep = RestrictKeep::OnlyMe;
    db.restrict_page(&stage.owner, theirs, keep).await?;
    assert_eq!(own(&here).await?, HashSet::new());
    assert_eq!(own(&stage.owner).await?, only(theirs));

    let edit = PageEdit::SetTitle {
        title: PageTitle::try_from("Renamed".to_owned())?,
        expected: None,
    };
    db.edit_page(member, page, &edit).await?;
    assert_eq!(own(member).await?, only(page));
    // No search shows what is in the trash, so there is nothing to wait for.
    db.trash_page(member, page).await?;
    assert_eq!(own(member).await?, HashSet::new());
    stage.close().await
}
