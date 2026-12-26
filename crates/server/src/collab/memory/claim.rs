//! Asking for memory, and waiting a moment while others make way.

use std::time::Duration;

use tokio::time::timeout;
use zettel_collab::CloseReason;

use super::ledger::{Amounts, Ledger, Load, Need, Party, Payer, Purpose, Shortage};
use super::making_way::{who_goes, who_is_closed};
use crate::collab::{Rooms, now};

/// How long somebody waits for the memory of a page that goes. It has saved everything, or does so now.
const FOR_OTHERS: Duration = Duration::from_secs(5);
/// How long somebody waits until others have read what is on its way to them.
pub(in crate::collab) const FOR_READERS: Duration = Duration::from_secs(60);
/// And until edits are saved, so that there is room for the next ones.
pub(in crate::collab) const FOR_SAVES: Duration = Duration::from_secs(5);
/// Between two looks, though nobody has given anything back.
const LOOK_AGAIN: Duration = Duration::from_millis(250);

impl From<Shortage> for CloseReason {
    fn from(shortage: Shortage) -> Self {
        match shortage {
            Shortage::OfAccount => Self::TooMuchOpen,
            Shortage::OfAll => Self::Busy,
        }
    }
}

impl Rooms {
    /// Memory for a page. If there is not enough, pages that nobody has open any more go, and whoever asks waits
    /// for that. Only if they are not enough either is a page closed that somebody has open. Hold nothing meanwhile
    /// that others wait for.
    pub(in crate::collab) async fn claim(
        &self,
        payer: Payer,
        purpose: Purpose,
        bytes: usize,
    ) -> Result<Load, Shortage> {
        self.claim_among(|| payer.into(), purpose, bytes).await
    }

    /// The same for everybody who waits for a page, which can be more people each time that it is looked at.
    pub(in crate::collab) async fn claim_among(
        &self,
        party: impl Fn() -> Party,
        purpose: Purpose,
        bytes: usize,
    ) -> Result<Load, Shortage> {
        let ledger = &self.pools.open;
        let take = || ledger.take_among(&party(), purpose, bytes);
        let make_way = |shortage| {
            let looking = self.pools.looking.begin();
            // Somebody else has just had pages go, and there may be enough in a moment.
            let Some(_looking) = looking else { return true };
            // What others have may also be on its way into a room, and out of it again.
            self.make_way(ledger.need(&party(), purpose, bytes)) || shortage == Shortage::OfAll
        };
        wait_for(ledger, take, FOR_OTHERS, make_way).await
    }

    /// Has pages go that nobody has open. `false`: there is no way to get as much as that.
    fn make_way(&self, need: Need) -> bool {
        let fits = |going| self.pools.open.would_fit(need, going).is_ok();
        let empty = self.registry.empty(need.payer);
        if let Some(leaving) = who_goes(empty, fits) {
            leaving
                .iter()
                .for_each(|room| self.registry.send_away(room));
            return true;
        }
        self.close_pages(need)
    }

    /// Not even all the pages that nobody has open would be enough. So whoever has more than twice what the one who
    /// asks would have then loses a page. Otherwise a few accounts could take everything, one after the other. It is
    /// never somebody with less than half of an even share: they are not the reason that there is nothing left.
    fn close_pages(&self, need: Need) -> bool {
        let ledger = &self.pools.open;
        let empty = self.registry.empty(need.payer);
        let mut without = Amounts::default();
        empty.iter().for_each(|room| without.add(room.amounts));
        let fits = |mut going: Amounts| {
            going.add(without);
            ledger.would_fit(need, going).is_ok()
        };
        let mut accounts = ledger.accounts();
        // All that they have, as for the others, also if it is only to write a little more.
        let theirs = need.payer.account.and_then(|who| accounts.remove(&who));
        let even_share = ledger.size() / (accounts.len() + need.among);
        let twice_as_much = 2 * (theirs.unwrap_or(0) + need.part());
        let at_least = twice_as_much.max(even_share / 2);
        let pages = self.registry.occupied(need.payer);
        let Some(closed) = who_is_closed(pages, accounts, at_least, fits) else {
            return false;
        };
        for (room, account) in &closed {
            let page = room.body.page_id().0;
            tracing::warn!(?page, "a page is closed because others need its memory");
            self.registry.close_page(room, *account);
        }
        empty
            .iter()
            .for_each(|room| self.registry.send_away(&room.who));
        true
    }

    /// Memory for something that is on its way, [to a client](FOR_READERS) or [from one](FOR_SAVES). Those who read
    /// slowly are cut off if somebody else could not have it otherwise.
    pub(in crate::collab) async fn claim_moving(
        &self,
        payer: Payer,
        bytes: usize,
        patience: Duration,
    ) -> Result<Load, Shortage> {
        let make_way = |_| {
            self.cut_slow_readers(payer, bytes);
            // What is on its way arrives by itself.
            true
        };
        let ledger = &self.pools.moving;
        let take = || ledger.take(payer, Purpose::Have, bytes);
        wait_for(ledger, take, patience, make_way).await
    }

    fn cut_slow_readers(&self, payer: Payer, bytes: usize) {
        let ledger = &self.pools.moving;
        let need = ledger.need(&payer.into(), Purpose::Have, bytes);
        let fits = |going: Amounts| {
            let shortage = ledger.would_fit(need, going);
            // Then it is their own that they wait for.
            matches!(shortage, Ok(()) | Err(Shortage::OfAccount))
        };
        self.pools.slow.cut(payer, fits);
    }
}

/// `make_way` says whether waiting is of any use.
async fn wait_for(
    ledger: &Ledger,
    take: impl Fn() -> Result<Load, Shortage>,
    patience: Duration,
    make_way: impl Fn(Shortage) -> bool,
) -> Result<Load, Shortage> {
    let until = now() + patience;
    loop {
        // Before asking, so that nothing is missed in between.
        let freed = ledger.freed();
        let shortage = match take() {
            Ok(load) => return Ok(load),
            Err(shortage) => shortage,
        };
        if now() >= until || !make_way(shortage) {
            return Err(shortage);
        }
        // Either way it asks again.
        let _ = timeout(LOOK_AGAIN, freed).await;
    }
}
