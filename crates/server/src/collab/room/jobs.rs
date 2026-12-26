//! What a room asks for that takes the database: it goes on meanwhile, and hears how it ended.

use std::sync::Arc;
use std::time::Duration;

use zettel_collab::{
    CloseReason, Generation, OpenBody, Position, SettleNews, SettleWish, StartOverReason,
    StartOverResult,
};
use zettel_db::body::Opened;

use crate::Lane;
use crate::collab::registry::Handle;
use crate::collab::settle::{self, Settled, Work};
use crate::collab::{Rooms, restart, stored_bytes, weigh, weigh_stored};

const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(5);

/// How a job ended.
#[derive(Debug)]
pub(super) enum Done {
    /// And the memory that the document takes.
    Reloaded(Box<OpenBody>, usize),
    Settled(SettleWish, SettleNews),
    StartedOver(StartOverResult),
    /// The page is not what the room thinks it is, so there is nothing to go on with.
    Ended(CloseReason),
}

/// Reads the page again until that works. The room waits, and nobody loses anything.
pub(super) async fn reload(rooms: Arc<Rooms>, handle: Arc<Handle>, generation: Generation) -> Done {
    let mut pause = FIRST_RETRY;
    loop {
        match rooms.store.open_body(handle.body).await {
            Ok(Opened::Body(body)) if body.body.generation == generation => {
                let bytes = stored_bytes(&body.content);
                let of = |body: &OpenBody| weigh_stored(&body.content);
                match weigh(&rooms.cpu, Lane::Interactive, body, bytes, of).await {
                    Ok((body, weight)) => return Done::Reloaded(Box::new(body), weight),
                    Err(panic) => {
                        let page = handle.body.page_id().0;
                        tracing::error!(error = ?anyhow::Error::from(panic), ?page, "weighing a page has a fault");
                    }
                }
            }
            Ok(Opened::Body(_)) => return Done::Ended(CloseReason::StartedOver),
            Ok(Opened::Damaged(_)) => return Done::Ended(CloseReason::Unreadable),
            Ok(Opened::Gone) => return Done::Ended(CloseReason::Gone),
            Err(error) => {
                let page = handle.body.page_id().0;
                tracing::warn!(error = ?anyhow::Error::from(error), ?page, "a page cannot be read again yet");
            }
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LAST_RETRY);
    }
}

pub(super) async fn settle(
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
    generation: Generation,
    wish: SettleWish,
) -> Done {
    let work = Work::of_room(&handle, generation, wish);
    match settle::settle(&rooms, handle.body, work).await {
        Settled::News(news) => Done::Settled(wish, news),
        Settled::Ended(why) => Done::Ended(why),
    }
}

pub(super) async fn start_over(
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
    reason: StartOverReason,
    from: Position,
) -> Done {
    Done::StartedOver(restart::start_over(&rooms, handle.body, reason, from).await)
}
