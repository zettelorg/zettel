//! The inbox of everybody. Each member was told of every comment in their workspace, whether or not they can
//! open its page, and has read some. So an inbox shows what its person was told of the pages that they can open
//! at that moment, all of it and nothing else, and what is unread is counted of exactly that.

use anyhow::{Context as _, Result, ensure};
use uuid::Uuid;
use zettel_api::{InParts, NotificationList, NotificationState, Unread, UnreadWorkspaceList};
use zettel_ops::Operation;
use zettel_test_support::TestDb;

use super::complete::is_in;
use super::people::{Caller, Stage};
use super::truth::{Truth, VIEW};

/// One for each member and each comment of their workspace, of every kind in turn, and every fourth is read.
const TOLD: &str = "
    INSERT INTO notifications
           (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id, read_at)
    SELECT t.workspace_id, uuidv7(), t.user_id,
           (ARRAY['comment_mention', 'reply', 'page_comment'])[1 + (t.number % 3)::int],
           t.page_id, t.thread_id, t.id, t.author_id, CASE WHEN t.number % 4 = 0 THEN now() END
      FROM (SELECT c.workspace_id, c.page_id, c.thread_id, c.id, c.author_id, m.user_id,
                   row_number() OVER (ORDER BY c.id, m.user_id) AS number
              FROM comments c JOIN memberships m USING (workspace_id)) t";

pub(super) async fn mark(db: &TestDb) -> Result<()> {
    ensure!(db.run(TOLD, &[]).await? > 0, "nobody is told anything");
    Ok(())
}

/// Whether this is the list of what somebody was told.
pub(super) fn lists(operation: &Operation) -> bool {
    operation.id.as_str() == "list_notifications"
}

/// Each state that the list is asked for.
pub(super) fn states() -> impl Iterator<Item = String> {
    let states = [NotificationState::Unread, NotificationState::Read].into_iter();
    states.map(|state| format!("?state={}", state.as_str()))
}

/// A notification as its row has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Told {
    id: Uuid,
    is_unread: bool,
}

/// What `caller` was told in a workspace and can see now, newest first: of the pages that are not in the trash
/// and that they can open, where they reach.
async fn theirs(db: &TestDb, workspace: Uuid, truth: &Truth, caller: &Caller) -> Result<Vec<Told>> {
    let rows = "SELECT concat_ws(' ', id, page_id, read_at IS NULL) FROM notifications
                 WHERE workspace_id = $1::uuid AND user_id = $2::uuid ORDER BY id DESC";
    let values = [workspace.to_string(), caller.user.to_string()];
    let rows = db.texts(rows, &[&values[0], &values[1]]).await?;
    let mut told = Vec::new();
    for row in rows.into_iter().flatten() {
        let mut parts = row.split(' ');
        let mut part = || parts.next().context("a part is missing");
        let (id, page, is_unread) = (part()?.parse()?, part()?.parse()?, part()? == "t");
        let is_shown = |page: &super::truth::Page| {
            page.trash_root.is_none() && truth.on_page(caller, page) >= VIEW
        };
        if truth.page(page).is_some_and(is_shown) {
            told.push(Told { id, is_unread });
        }
    }
    Ok(told)
}

/// A whole list, part by part.
async fn listed(stage: &Stage, caller: &Caller, at: &str, state: &str) -> Result<Vec<Told>> {
    let (mut all, mut after) = (Vec::new(), String::new());
    loop {
        let uri = format!("{at}?{state}{after}");
        let part: NotificationList = caller.get(&stage.app, &uri).await?.json().context(uri)?;
        ensure!(part.items.len() <= usize::from(NotificationList::MOST));
        all.extend(part.items.iter().map(|told| Told {
            id: told.id.0,
            is_unread: told.state == NotificationState::Unread,
        }));
        match part.next {
            Some(next) => after = format!("&after={}", next.0),
            None => return Ok(all),
        }
    }
}

/// The inbox of `caller` in `workspace` is what they were told of the pages that they can open now, in the list,
/// in each state and in the count, and in what a browser asks about all workspaces at once.
pub(super) async fn check(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    caller: &Caller,
) -> Result<()> {
    if !is_in(truth, workspace, caller) {
        return Ok(());
    }
    let at = format!("/api/workspaces/{workspace}/notifications");
    // The assistant of the server has nothing of anybody's inbox: its routes are a list, and these are not on it.
    if caller.is_assistant {
        for uri in [
            at.clone(),
            format!("{at}/count"),
            "/api/me/unread".to_owned(),
        ] {
            let answer = caller.get(&stage.app, &uri).await?;
            ensure!(!answer.status.is_success(), "the assistant reads {uri}");
        }
        return Ok(());
    }
    let expected = theirs(&stage.db, workspace, truth, caller).await?;
    let all = listed(stage, caller, &at, "").await?;
    ensure!(all == expected, "the inbox is {all:?} and not {expected:?}");
    for (state, wanted) in [("state=unread", true), ("state=read", false)] {
        let some = listed(stage, caller, &at, state).await?;
        let expected = expected.iter().filter(|told| told.is_unread == wanted);
        let expected: Vec<_> = expected.copied().collect();
        ensure!(some == expected, "{state} is {some:?} and not {expected:?}");
    }
    let unread = expected.iter().filter(|told| told.is_unread).count();
    let unread = Unread::counted(u32::try_from(unread)?);
    let uri = format!("{at}/count");
    let counted: Unread = caller.get(&stage.app, &uri).await?.json().context(uri)?;
    ensure!(
        counted == unread,
        "{counted:?} are counted, and {unread:?} are listed"
    );

    // Somebody at a browser asks about all of their workspaces at once: this one is there with the same count,
    // or not at all.
    if caller.only_with.is_none() {
        let everywhere = caller.get(&stage.app, "/api/me/unread").await?;
        let everywhere: UnreadWorkspaceList = everywhere.json().context("/api/me/unread")?;
        let everywhere = everywhere.items;
        let mut here = everywhere
            .iter()
            .filter(|it| it.workspace_id.0 == workspace);
        let (here, expected) = (here.next().map(|it| it.unread), Some(unread));
        let expected = expected.filter(|unread| !unread.is_nothing());
        ensure!(
            here == expected,
            "of all workspaces {here:?}, and here {expected:?}"
        );
    }
    Ok(())
}
