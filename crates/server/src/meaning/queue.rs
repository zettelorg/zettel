//! Which page the model reads next.
//!
//! - A page that somebody edits waits until they have been quiet for a while. If they never are, it is read from time to
//!   time. What was edited last goes first.
//! - Then come the pages that a comparison with the database has found, in the same order: all of a new workspace, or
//!   those that another model has read.
//! - Workspaces take turns, page by page. So a large one keeps nobody waiting for long.
//!
//! A page that cannot be read is tried again later, and each time that it fails later still. Nobody waits for it.
//!
//! It has the ids of a thousand pages of a workspace at most. If more are edited at once, as by an import, the workspace is
//! compared once they are quiet.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use tokio::time::Instant;
use zettel_api::{PageId, WorkspaceId};

/// How many pages are known by name, of those that were edited and of those that were found.
pub(super) const MOST: usize = if cfg!(test) { 4 } else { 1_000 };

/// How long things wait.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// Since the last edit of a page.
    pub(super) quiet: Duration,
    /// Since the first one, while there is always another.
    pub(super) steady: Duration,
    /// Between two comparisons of a workspace, whatever was heard. Nothing should be found.
    pub(super) compared: Duration,
    /// After something failed for the first time. Twice as long after each further time, up to `compared`.
    pub(super) again: Duration,
}

impl Patience {
    pub(super) fn after(&self, times: u32) -> Duration {
        let doubled = 2_u32.saturating_pow(times.saturating_sub(1));
        self.again.saturating_mul(doubled).min(self.compared)
    }
}

pub(super) const PATIENCE: Patience = Patience {
    quiet: Duration::from_secs(60),
    steady: Duration::from_mins(10),
    compared: Duration::from_hours(1),
    again: Duration::from_secs(30),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// Ask the database which workspaces there are.
    Find,
    Read(WorkspaceId, PageId),
    /// Ask the database which pages of it were not read.
    Compare(WorkspaceId),
    /// Nothing is due before that. `None`: nothing at all.
    Wait(Option<Instant>),
}

/// What a comparison has found.
#[derive(Debug, Clone, Copy)]
pub(super) struct Found {
    /// There are pages to read that did not wait already.
    is_new: bool,
    /// So many could not be read, and are tried again later.
    failed: usize,
}

/// A page that cannot be read at all keeps nobody waiting. If it is more than these, it is not because of the pages.
const MOST_FAILED: usize = 20;

impl Found {
    /// Whether everything was read, but for what somebody is writing at this moment.
    pub(super) fn is_all_read(self) -> bool {
        !self.is_new && self.failed <= MOST_FAILED
    }
}

#[derive(Debug)]
pub(super) struct Queue {
    patience: Patience,
    /// Whose turn it is.
    turns: VecDeque<WorkspaceId>,
    workspaces: HashMap<WorkspaceId, Waiting>,
    /// Somebody can have made one that nobody here has heard of.
    is_to_find: bool,
    /// The last step is being done.
    is_at_work: bool,
}

#[derive(Debug, Default)]
struct Waiting {
    edited: HashMap<PageId, Edited>,
    /// The last edited first.
    found: VecDeque<PageId>,
    compare_at: Option<Instant>,
    /// How often it could not be compared, since it could.
    uncompared: u32,
    failed: HashMap<PageId, Failed>,
}

/// A page that could not be read the last time.
#[derive(Debug, Clone, Copy)]
struct Failed {
    times: u32,
    /// `None` while it is tried again.
    again: Option<Instant>,
}

#[derive(Debug, Clone, Copy)]
struct Edited {
    first: Instant,
    last: Instant,
}

impl Edited {
    fn due(self, patience: &Patience) -> Instant {
        (self.last + patience.quiet).min(self.first + patience.steady)
    }
}

impl Waiting {
    fn compare(&mut self, at: Instant) {
        self.compare_at = Some(self.compare_at.map_or(at, |before| before.min(at)));
    }

    /// The page that was edited last of those that are due.
    fn take_due(&mut self, patience: &Patience, now: Instant) -> Option<PageId> {
        let due = self.edited.iter();
        let due = due.filter(|(_, edited)| edited.due(patience) <= now);
        let (page, _) = due.max_by_key(|(page, edited)| (edited.last, page.0))?;
        let page = *page;
        self.edited.remove(&page);
        Some(page)
    }

    fn take_failed(&mut self, now: Instant) -> Option<PageId> {
        let is_due = |failed: &Failed| failed.again.is_some_and(|at| at <= now);
        let mut failed = self.failed.iter_mut();
        let (page, failed) = failed.find(|(_, failed)| is_due(failed))?;
        failed.again = None;
        Some(*page)
    }

    fn next(&mut self, patience: &Patience, now: Instant) -> Option<Next> {
        let page = self
            .take_due(patience, now)
            .or_else(|| self.take_failed(now))
            .or_else(|| self.found.pop_front());
        if let Some(page) = page {
            return Some(Next::Read(page));
        }
        self.compare_at.take_if(|at| *at <= now)?;
        Some(Next::Compare)
    }

    fn next_at(&self, patience: &Patience) -> Option<Instant> {
        let edited = self.edited.values().map(|edited| edited.due(patience));
        let failed = self.failed.values().filter_map(|failed| failed.again);
        edited.chain(failed).chain(self.compare_at).min()
    }
}

enum Next {
    Read(PageId),
    Compare,
}

impl Queue {
    pub(super) fn new(patience: Patience) -> Self {
        Self {
            patience,
            turns: VecDeque::new(),
            workspaces: HashMap::new(),
            is_to_find: false,
            is_at_work: false,
        }
    }

    fn of(&mut self, workspace: WorkspaceId) -> &mut Waiting {
        self.workspaces.entry(workspace).or_insert_with(|| {
            self.turns.push_back(workspace);
            Waiting::default()
        })
    }

    /// Somebody has changed these pages just now.
    pub(super) fn edited(&mut self, workspace: WorkspaceId, pages: &[PageId], now: Instant) {
        let quiet = self.patience.quiet;
        let is_new = !self.workspaces.contains_key(&workspace);
        let waiting = self.of(workspace);
        if is_new {
            // It was made a moment ago, and not everything in it need have been heard of.
            waiting.compare(now + quiet);
        }
        for page in pages {
            if let Some(edited) = waiting.edited.get_mut(page) {
                edited.last = now;
            } else if waiting.edited.len() < MOST {
                let edited = Edited {
                    first: now,
                    last: now,
                };
                waiting.edited.insert(*page, edited);
            } else {
                waiting.compare(now + quiet);
            }
        }
    }

    /// These are in the trash, or gone.
    pub(super) fn gone(&mut self, workspace: WorkspaceId, pages: &[PageId]) {
        if let Some(waiting) = self.workspaces.get_mut(&workspace) {
            waiting.edited.retain(|page, _| !pages.contains(page));
            waiting.found.retain(|page| !pages.contains(page));
            waiting.failed.retain(|page, _| !pages.contains(page));
        }
    }

    pub(super) fn forget(&mut self, workspace: WorkspaceId) {
        self.workspaces.remove(&workspace);
        self.turns.retain(|other| *other != workspace);
    }

    /// The workspace is compared with the database.
    pub(super) fn compare(&mut self, workspace: WorkspaceId, at: Instant) {
        self.of(workspace).compare(at);
    }

    /// Nobody knows what has happened: whatever workspace there is, it is compared.
    pub(super) fn find_all(&mut self) {
        self.is_to_find = true;
    }

    /// Another model reads from now on. Whatever waits was waiting for the one before: who has edited a page a moment ago, and what
    /// could not be read. This one has read none of it, so all of it is compared, and nothing counts as done for waiting.
    pub(super) fn begin_anew(&mut self) {
        self.turns.clear();
        self.workspaces.clear();
        self.find_all();
    }

    /// How many pages a comparison is asked for: so many that those which cannot be read hide no others.
    pub(super) fn wanted(&self, workspace: WorkspaceId) -> usize {
        let failed = self.workspaces.get(&workspace).map(|it| it.failed.len());
        MOST + failed.unwrap_or_default()
    }

    /// What a comparison has found, the last edited first. If it is as many as were [`wanted`](Self::wanted), there can be
    /// more.
    pub(super) fn found(
        &mut self,
        workspace: WorkspaceId,
        pages: Vec<PageId>,
        now: Instant,
    ) -> Found {
        let Patience {
            compared, quiet, ..
        } = self.patience;
        let is_more = pages.len() >= self.wanted(workspace);
        let waiting = self.of(workspace);
        waiting.uncompared = 0;
        // Somebody is writing there, or it waits for another try.
        let known =
            |page: &PageId| waiting.edited.contains_key(page) || waiting.failed.contains_key(page);
        let found: VecDeque<PageId> = pages.into_iter().filter(|page| !known(page)).collect();
        let again = match (is_more, found.is_empty()) {
            (true, false) => now,
            // All of them wait already, and whoever asks at once is told of the same ones.
            (true, true) => now + quiet,
            (false, _) => now + compared,
        };
        let what = Found {
            is_new: is_more || !found.is_empty(),
            failed: waiting.failed.len(),
        };
        waiting.found = found;
        waiting.compare(again);
        what
    }

    /// The workspace could not be compared, and that is not because everything is away.
    pub(super) fn not_compared(&mut self, workspace: WorkspaceId, now: Instant) {
        let patience = self.patience;
        let waiting = self.of(workspace);
        waiting.uncompared += 1;
        waiting.compare(now + patience.after(waiting.uncompared));
    }

    /// It could not be read now, because everything is away.
    pub(super) fn put_back(&mut self, workspace: WorkspaceId, page: PageId) {
        self.of(workspace).found.push_front(page);
    }

    /// It could not be read, and others can.
    pub(super) fn failed(&mut self, workspace: WorkspaceId, page: PageId, now: Instant) {
        let patience = self.patience;
        let failed = &mut self.of(workspace).failed;
        let failed = failed.entry(page).or_insert(Failed {
            times: 0,
            again: None,
        });
        failed.times += 1;
        failed.again = Some(now + patience.after(failed.times));
    }

    /// It was read. Says whether all that the last comparison of its workspace has found was tried by now.
    pub(super) fn done(&mut self, workspace: WorkspaceId, page: PageId) -> bool {
        let Some(waiting) = self.workspaces.get_mut(&workspace) else {
            return false;
        };
        waiting.failed.remove(&page);
        waiting.found.is_empty()
    }

    /// Takes the next step out of the queue. The one before is done, or was given up.
    pub(super) fn next(&mut self, now: Instant) -> Step {
        let step = self.take(now);
        self.is_at_work = !matches!(step, Step::Wait(_));
        step
    }

    fn take(&mut self, now: Instant) -> Step {
        if std::mem::take(&mut self.is_to_find) {
            return Step::Find;
        }
        for _ in 0..self.turns.len() {
            self.turns.rotate_left(1);
            let Some(workspace) = self.turns.back().copied() else {
                break;
            };
            let waiting = self.workspaces.get_mut(&workspace);
            match waiting.and_then(|it| it.next(&self.patience, now)) {
                Some(Next::Read(page)) => return Step::Read(workspace, page),
                Some(Next::Compare) => return Step::Compare(workspace),
                None => {}
            }
        }
        let waiting = self.workspaces.values();
        Step::Wait(waiting.filter_map(|it| it.next_at(&self.patience)).min())
    }

    pub(super) fn is_settled(&self, now: Instant) -> bool {
        let is_compared = |it: &Waiting| it.compare_at.is_some_and(|at| at > now);
        let is_idle = !self.is_at_work && !self.is_to_find;
        is_idle
            && !self.workspaces.is_empty()
            && self.workspaces.values().all(is_compared)
            && self.len() == 0
    }

    pub(super) fn len(&self) -> usize {
        let waiting = self.workspaces.values();
        waiting.map(|it| it.edited.len() + it.found.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn page(number: u128) -> PageId {
        PageId(Uuid::from_u128(number))
    }

    fn workspace(number: u128) -> WorkspaceId {
        WorkspaceId(Uuid::from_u128(number))
    }

    const A_SECOND: Duration = Duration::from_secs(1);

    #[tokio::test(start_paused = true)]
    async fn a_page_is_read_when_whoever_writes_is_quiet() {
        let begin = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let a = workspace(1);
        assert_eq!(queue.next(begin), Step::Wait(None));
        queue.found(a, vec![], begin);
        queue.edited(a, &[page(1)], begin);
        queue.edited(a, &[page(2)], begin + 5 * A_SECOND);
        queue.edited(a, &[page(1)], begin + 30 * A_SECOND);
        let due = begin + 65 * A_SECOND;
        assert_eq!(queue.next(begin + 50 * A_SECOND), Step::Wait(Some(due)));
        assert_eq!(queue.next(due), Step::Read(a, page(2)));
        // Both are due, and the one that was edited last goes first.
        queue.edited(a, &[page(3)], begin + 20 * A_SECOND);
        let later = begin + 100 * A_SECOND;
        assert_eq!(queue.next(later), Step::Read(a, page(1)));
        assert_eq!(queue.next(later), Step::Read(a, page(3)));
        let compared = begin + PATIENCE.compared;
        assert_eq!(queue.next(later), Step::Wait(Some(compared)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_never_rests_is_read_from_time_to_time() {
        let begin = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let mut read = 0;
        for second in 0..3_600 {
            let now = begin + second * A_SECOND;
            queue.edited(workspace(1), &[page(1)], now);
            read += u32::from(matches!(queue.next(now), Step::Read(..)));
        }
        assert_eq!(read, 5);
    }

    /// Somebody changes as many pages as are known by name, while there is always more to compare.
    #[tokio::test(start_paused = true)]
    async fn nobody_compares_again_at_once_for_pages_that_are_being_edited() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let a = workspace(1);
        let many: Vec<PageId> = (0..4).map(page).collect();
        assert_eq!(many.len(), MOST);
        queue.found(a, vec![], now);
        queue.edited(a, &many, now);
        queue.compare(a, now);
        assert_eq!(queue.next(now), Step::Compare(a));
        queue.found(a, many, now);
        assert_eq!(queue.next(now), Step::Wait(Some(now + PATIENCE.quiet)));
    }

    #[tokio::test(start_paused = true)]
    async fn workspaces_take_turns() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let (a, b) = (workspace(1), workspace(2));
        queue.found(a, vec![page(1), page(2), page(3)], now);
        queue.found(b, vec![page(7)], now);
        let steps: Vec<Step> = (0..4).map(|_| queue.next(now)).collect();
        assert_eq!(
            steps,
            [
                Step::Read(a, page(1)),
                Step::Read(b, page(7)),
                Step::Read(a, page(2)),
                Step::Read(a, page(3)),
            ]
        );
        // Each is compared again after a while.
        assert_eq!(queue.next(now), Step::Wait(Some(now + PATIENCE.compared)));
        let later = now + PATIENCE.compared;
        assert!(matches!(queue.next(later), Step::Compare(_)));
        assert_eq!(queue.next(now), Step::Wait(Some(now + PATIENCE.compared)));
        queue.find_all();
        assert_eq!(queue.next(now), Step::Find);
        queue.compare(a, now);
        assert!(matches!(queue.next(now), Step::Compare(_)));
    }

    /// Otherwise a page that was edited a minute ago would count as read by a model that has never seen it.
    #[tokio::test(start_paused = true)]
    async fn another_model_waits_for_nothing() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let a = workspace(1);
        queue.edited(a, &[page(1)], now);
        queue.failed(a, page(2), now);
        queue.begin_anew();
        assert_eq!(queue.next(now), Step::Find);
        queue.compare(a, now);
        assert_eq!(queue.next(now), Step::Compare(a));
        let found = queue.found(a, vec![page(1), page(2)], now);
        assert!(!found.is_all_read());
        assert_eq!(queue.next(now), Step::Read(a, page(1)));
        assert_eq!(queue.next(now), Step::Read(a, page(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn very_many_pages_are_not_kept_by_name() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let a = workspace(1);
        let many: Vec<PageId> = (0..100).map(page).collect();
        queue.edited(a, &many, now);
        assert_eq!(queue.len(), MOST);
        let quiet = now + PATIENCE.quiet;
        for _ in 0..MOST {
            assert!(matches!(queue.next(quiet), Step::Read(..)));
        }
        assert_eq!(queue.next(quiet), Step::Compare(a));
        // As many as fit were found, so there can be more: it is asked again when they are read.
        queue.found(a, many[..MOST].to_vec(), quiet);
        for _ in 0..MOST {
            assert!(matches!(queue.next(quiet), Step::Read(..)));
        }
        assert_eq!(queue.next(quiet), Step::Compare(a));
    }

    /// A workspace that was made while the server runs has pages that nobody has heard of, as after an import.
    #[tokio::test(start_paused = true)]
    async fn a_new_workspace_is_compared_as_well() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let new = workspace(7);
        queue.edited(new, &[page(1)], now);
        let quiet = now + PATIENCE.quiet;
        assert_eq!(queue.next(quiet), Step::Read(new, page(1)));
        assert_eq!(queue.next(quiet), Step::Compare(new));
        queue.found(new, vec![], quiet);
        // And from then on as any other.
        assert_eq!(
            queue.next(quiet),
            Step::Wait(Some(quiet + PATIENCE.compared))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_fails_each_time_is_in_nobodys_way() {
        let begin = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let a = workspace(1);
        let all = vec![page(1), page(2), page(3), page(4)];
        queue.found(a, all.clone(), begin);
        assert_eq!(queue.next(begin), Step::Read(a, page(1)));
        queue.failed(a, page(1), begin);
        for number in 2..=4 {
            assert_eq!(queue.next(begin), Step::Read(a, page(number)));
        }
        // It is found again, and does not come sooner for it. Nor does it hide what is behind it.
        assert_eq!(queue.next(begin), Step::Compare(a));
        assert_eq!(queue.wanted(a), MOST + 1);
        queue.found(a, vec![page(1), page(5)], begin);
        assert_eq!(queue.next(begin), Step::Read(a, page(5)));
        // Later each time, up to an hour.
        let mut now = begin;
        for minutes in [0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 60.0, 60.0] {
            let due = now + Duration::from_secs_f64(minutes * 60.0);
            let step = loop {
                match queue.next(due) {
                    Step::Compare(_) => {
                        let found = queue.found(a, vec![page(1)], due);
                        assert!(found.is_all_read(), "one page keeps nobody waiting");
                    }
                    step @ (Step::Read(..) | Step::Wait(_) | Step::Find) => break step,
                }
            };
            assert_eq!(step, Step::Read(a, page(1)), "{minutes}");
            queue.failed(a, page(1), due);
            assert!(!matches!(queue.next(due + A_SECOND), Step::Read(..)));
            now = due;
        }
        queue.done(a, page(1));
        assert!(matches!(queue.next(now), Step::Wait(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_gone_waits_no_more() {
        let now = Instant::now();
        let mut queue = Queue::new(PATIENCE);
        let (a, b) = (workspace(1), workspace(2));
        queue.edited(a, &[page(1), page(2)], now);
        queue.found(a, vec![page(3), page(2), page(4)], now);
        queue.found(b, vec![page(5)], now);
        // Page 2 is being written, so it is not among those that were found.
        assert_eq!(queue.len(), 5);
        queue.gone(a, &[page(1), page(3)]);
        queue.forget(b);
        assert_eq!(queue.next(now), Step::Read(a, page(4)));
        queue.put_back(a, page(4));
        assert_eq!(queue.next(now), Step::Read(a, page(4)));
        assert_eq!(queue.next(now + PATIENCE.quiet), Step::Read(a, page(2)));
        assert_eq!(queue.len(), 0);
    }
}
