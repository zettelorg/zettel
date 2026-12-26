//! When browsers were last told that a page has changed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;
use zettel_api::PageId;

/// How often they are told of one page. With 200 pages being typed in and 50 people looking, telling them
/// each time would have them read thousands of rows a second.
const EVERY: Duration = Duration::from_mins(1);

/// Remembers the pages of the last minute. It is not stored: after a start, everybody is told once more.
#[derive(Debug, Clone, Default)]
pub(crate) struct Told {
    pages: Arc<Mutex<HashMap<PageId, Instant>>>,
}

impl Told {
    pub(super) fn is_due(&self, page: PageId) -> bool {
        self.pages().get(&page).is_none_or(is_over)
    }

    pub(super) fn note(&self, page: PageId) {
        let mut pages = self.pages();
        pages.retain(|_, at| !is_over(at));
        pages.insert(page, Instant::now());
    }

    fn pages(&self) -> MutexGuard<'_, HashMap<PageId, Instant>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn is_over(at: &Instant) -> bool {
    at.elapsed() >= EVERY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_page_is_due_once_a_minute_and_then_forgotten() {
        let told = Told::default();
        let (a, b) = (PageId::generate(), PageId::generate());
        assert!(told.is_due(a));
        told.note(a);
        assert!(!told.is_due(a));
        assert!(told.is_due(b), "each page has its own minute");
        tokio::time::advance(EVERY - Duration::from_millis(1)).await;
        assert!(!told.is_due(a));
        tokio::time::advance(Duration::from_millis(1)).await;
        assert!(told.is_due(a));
        told.note(b);
        assert_eq!(told.pages().len(), 1, "only those of the last minute");
    }
}
