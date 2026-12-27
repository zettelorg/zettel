//! The memory for jobs, which load a page a second time.

use tokio::sync::OwnedSemaphorePermit;

use crate::places::Places;

const MIB: usize = 1 << 20;

/// What a job takes at its peak, in halves of what the document takes: the document itself, what is made from it,
/// and a snapshot that is loaded to prove that it is right. A test measures it.
const HALVES: usize = 9;

/// Where jobs wait until there is memory for them, in the order in which they came. Whoever writes a search index has
/// its memory from here as well, and is the only one who may keep it for long: it gives it back as soon as it hears
/// that somebody waits. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Jobs {
    mib: usize,
    places: Places,
}

/// The memory for one job. It is to be held for as long as anything of the page is there.
#[derive(Debug)]
pub(crate) struct Job {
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
    pub(crate) fn new(size: usize) -> Self {
        let mib = size / MIB;
        Self {
            mib,
            places: Places::new(mib),
        }
    }

    /// The weight of the largest document that there is memory for.
    pub(super) fn largest(&self) -> usize {
        self.mib * MIB * 2 / HALVES
    }

    /// What there is for all of them.
    pub(crate) fn size(&self) -> usize {
        self.mib * MIB
    }

    /// Waits for the memory for a job with a document of this weight. For one that is too large for that, it is
    /// all there is, and the job goes alone.
    pub(in crate::collab) async fn claim(&self, weight: usize) -> Job {
        self.claim_bytes(peak(weight)).await
    }

    /// The same for something else that takes so much.
    pub(crate) async fn claim_bytes(&self, bytes: usize) -> Job {
        let mib = self.needed(bytes);
        // An error would only mean that there is no limit.
        self.job(mib, self.places.take(mib).await.ok())
    }

    /// The same, if it is there now.
    pub(crate) fn claim_free(&self, bytes: usize) -> Option<Job> {
        let mib = self.needed(bytes);
        let places = self.places.take_free(mib)?;
        Some(self.job(mib, Some(places)))
    }

    fn needed(&self, bytes: usize) -> u32 {
        let mib = bytes.div_ceil(MIB).clamp(1, self.mib);
        u32::try_from(mib).unwrap_or(u32::MAX)
    }

    fn job(&self, mib: u32, places: Option<OwnedSemaphorePermit>) -> Job {
        let mib = usize::try_from(mib).unwrap_or(usize::MAX);
        Job {
            _places: places,
            bytes: if mib == self.mib {
                usize::MAX
            } else {
                mib * MIB
            },
        }
    }

    /// Whether a job waits for memory.
    pub(crate) fn are_wanted(&self) -> bool {
        self.places.are_wanted()
    }

    /// Ready when one does.
    pub(crate) async fn wanted(&self) {
        self.places.wanted().await;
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
