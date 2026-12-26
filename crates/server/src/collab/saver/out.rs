//! Which pages are in a save that has not ended.
//!
//! A room can go while its last save is on its way: it has a fault, or its task has died. The save ends all the
//! same, so nobody may read the page before that, or the next room would begin with what is no longer so.

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::sync::watch;
use zettel_api::PageId;

/// How many saves each page is in. A page in none is not in here.
#[derive(Debug, Clone)]
pub(super) struct Out(Arc<watch::Sender<BTreeMap<PageId, usize>>>);

/// The pages of one save. They are out until this is dropped, whatever ends the save.
#[derive(Debug)]
pub(super) struct Sent {
    out: Out,
    pages: Vec<PageId>,
}

impl Default for Out {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::default()))
    }
}

impl Out {
    pub(super) fn send(&self, pages: impl Iterator<Item = PageId>) -> Sent {
        let pages: Vec<_> = pages.collect();
        self.0.send_modify(|out| {
            for page in &pages {
                *out.entry(*page).or_default() += 1;
            }
        });
        Sent {
            out: self.clone(),
            pages,
        }
    }

    /// Waits until this page is in no save.
    pub(super) async fn is_back(&self, page: PageId) {
        let mut out = self.0.subscribe();
        // This has the other end, so it does not fail.
        let _ = out.wait_for(|out| !out.contains_key(&page)).await;
    }
}

impl Drop for Sent {
    fn drop(&mut self) {
        self.out.0.send_modify(|out| {
            for page in &self.pages {
                if let Some(saves) = out.get_mut(page) {
                    *saves -= 1;
                    if *saves == 0 {
                        out.remove(page);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;

    use super::*;

    #[test]
    fn a_page_is_back_when_every_save_with_it_has_ended() {
        let out = Out::default();
        let (a, b) = (PageId::generate(), PageId::generate());
        let one = out.send([a, b].into_iter());
        let two = out.send([a].into_iter());
        assert!(out.is_back(PageId::generate()).now_or_never().is_some());
        drop(one);
        assert!(out.is_back(b).now_or_never().is_some());
        assert!(out.is_back(a).now_or_never().is_none());
        drop(two);
        assert!(out.is_back(a).now_or_never().is_some());
        assert!(out.0.borrow().is_empty());
    }
}
