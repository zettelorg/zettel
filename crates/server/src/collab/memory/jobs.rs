//! The memory for jobs, which load a page a second time.

use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const MIB: usize = 1 << 20;

/// What a job takes at its peak, in halves of what the document takes: the document itself, what is made from it,
/// and a snapshot that is loaded to prove that it is right. A test measures it.
const HALVES: usize = 9;

/// Where jobs wait until there is memory for them. In the order in which they came: nobody waits for one of them.
#[derive(Debug)]
pub(in crate::collab) struct Jobs {
    mib: usize,
    places: Arc<Semaphore>,
}

/// The memory for one job. It is to be held for as long as anything of the page is there.
#[derive(Debug)]
pub(in crate::collab) struct Job {
    _places: Option<OwnedSemaphorePermit>,
    bytes: usize,
}

impl Job {
    /// Whether it is enough for a document of this weight.
    pub(in crate::collab) fn covers(&self, weight: usize) -> bool {
        self.has(peak(weight))
    }

    /// Whether it has so many bytes.
    pub(super) fn has(&self, bytes: usize) -> bool {
        bytes <= self.bytes
    }
}

/// What a job with a document of this weight takes.
fn peak(weight: usize) -> usize {
    weight.saturating_mul(HALVES) / 2
}

impl Jobs {
    pub(super) fn new(size: usize) -> Self {
        let mib = size / MIB;
        Self {
            mib,
            places: Arc::new(Semaphore::new(mib)),
        }
    }

    /// The weight of the largest document that there is memory for.
    pub(super) fn largest(&self) -> usize {
        self.mib * MIB * 2 / HALVES
    }

    /// What there is for all of them.
    pub(super) fn size(&self) -> usize {
        self.mib * MIB
    }

    /// Waits for the memory for a job with a document of this weight. For one that is too large for that, it is
    /// all there is, and the job goes alone.
    pub(in crate::collab) async fn claim(&self, weight: usize) -> Job {
        self.claim_bytes(peak(weight)).await
    }

    /// The same for something else that takes so much.
    pub(super) async fn claim_bytes(&self, bytes: usize) -> Job {
        let mib = bytes.div_ceil(MIB).clamp(1, self.mib);
        let places = u32::try_from(mib).unwrap_or(u32::MAX);
        let places = Arc::clone(&self.places).acquire_many_owned(places).await;
        Job {
            // An error would only mean that there is no limit.
            _places: places.ok(),
            bytes: if mib == self.mib {
                usize::MAX
            } else {
                mib * MIB
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;

    use super::*;

    #[tokio::test]
    async fn a_job_waits_until_there_is_memory_for_it() {
        let jobs = Jobs::new(100 * MIB);
        assert_eq!(jobs.largest(), 200 * MIB / 9);
        let small = jobs.claim(100_000).await;
        assert!(small.covers(100_000) && !small.covers(300_000));
        let large = jobs.claim(jobs.largest() / 2).await;
        assert!(jobs.claim(jobs.largest()).now_or_never().is_none());
        drop((small, large));
        // It is larger than all that there is, and has to be done some time.
        let huge = jobs.claim(200 * MIB).now_or_never().unwrap();
        assert!(huge.covers(200 * MIB));
        assert!(jobs.claim(1).now_or_never().is_none());
    }
}
