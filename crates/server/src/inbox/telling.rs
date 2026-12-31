//! Tells people that they are mentioned in the text of a page, a while after the text was read.
//!
//! Who waits is in the database, with the time at which they are told, so this can be left at any moment, and the next
//! server goes on with it.

use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use zettel_db::inbox::MentionsDue;
use zettel_db::{Db, DbError, in_time};

/// How often to look whether somebody is to be told. Nobody says so: a mention becomes due by standing there.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// Where the mentions wait: the database, or that of a test.
trait Waiting: Sync {
    /// A page with mentions whose people are to be told now.
    type Page: Send;

    /// Some of them.
    fn due(&self) -> impl Future<Output = Result<Vec<Self::Page>, DbError>> + Send;

    /// Afterwards nobody waits on this page, or everybody who did.
    fn tell(&self, page: Self::Page) -> impl Future<Output = Result<(), DbError>> + Send;
}

impl Waiting for Db {
    type Page = MentionsDue;

    async fn due(&self) -> Result<Vec<MentionsDue>, DbError> {
        in_time(self.mentions_due()).await
    }

    async fn tell(&self, page: MentionsDue) -> Result<(), DbError> {
        in_time(self.tell_of_mentions(page)).await
    }
}

/// Goes on until `stop` is cancelled. One server runs this once, and two of them would do no harm.
pub async fn tell_of_mentions(db: Db, stop: CancellationToken) {
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(go_on(&db)).await;
}

/// Begins at once: a server that stopped may have left many of them.
async fn go_on(waiting: &impl Waiting) {
    loop {
        if let Err(error) = tell_all(waiting).await {
            tracing::warn!(?error, "who is mentioned on a page is told later");
        }
        sleep(LOOK_AGAIN).await;
    }
}

/// Goes on until nobody is left. A page that fails waits for the next look, and holds up no other of those that were
/// found with it.
async fn tell_all<W: Waiting>(waiting: &W) -> Result<(), DbError> {
    loop {
        let due = waiting.due().await?;
        if due.is_empty() {
            return Ok(());
        }
        let mut failed = Ok(());
        for page in due {
            let told = waiting.tell(page).await;
            failed = failed.and(told);
        }
        failed?;
    }
}

#[cfg(test)]
#[path = "telling_tests.rs"]
mod tests;
