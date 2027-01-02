//! How many exports run at a time, and the memory for what each keeps until its end.
//!
//! An export holds little of a page, and only for a moment: that is claimed where every reader claims it
//! (`content/memory.rs`). What it keeps for as long as it runs grows with the number of pages and files: where each
//! one goes in the archive, and the directory that a ZIP ends with. That is counted here, and an export that
//! would take more than there is for it is refused before its first byte.

use std::time::Duration;

use tokio::sync::OwnedSemaphorePermit;
use tokio::time::timeout;
use zettel_api::{ApiErrorCode, UserId};

use super::last::LastExports;
use crate::app_error::AppError;
use crate::http::fair::{FairLine, Place, Size};
use crate::http::turns::{COME_BACK, Room};
use crate::http::{Haste, Hurry, TIME_LIMIT};
use crate::memory::Memory;
use crate::places::Places;

const MIB: usize = 1 << 20;

/// An export reads every page once and takes a connection for as long as somebody downloads it: a few at a time
/// on a server, and one for each account, so that the others get on.
const TURNS: Size = Size {
    in_all: Room {
        running: 4,
        waiting: 12,
    },
    for_each: Room {
        running: 1,
        waiting: 2,
    },
    around: &[],
    crowd: 0,
};

/// How many connections exports hold at most, with those that wait. `files/mod.rs` adds up all of them.
pub(crate) const CONNECTIONS: usize = TURNS.in_all.running + TURNS.in_all.waiting;

/// How long somebody waits for a turn. The plan of a large workspace takes a while after that, and the answer
/// has to begin in time (`http::TIME_LIMIT`).
const PATIENCE: Duration = Duration::from_secs(10);

/// How long an export waits for memory that other exports have.
const PATIENCE_FOR_MEMORY: Duration = Duration::from_secs(5);

/// The least that there is for what exports keep, on a server with little memory.
const LEAST: usize = 16 * MIB;

const TOO_MANY_PAGES: &str = "this server has not enough memory to export so many pages at once: export a \
     space or a page, or give the server more memory";

/// The right to export, until it is dropped. There are few of them, so whoever has one has to take the export
/// at the least speed of the server, like a visitor: a connection that is slower is closed, and the turn is free.
#[derive(Debug)]
pub(super) struct Turn {
    _place: Place<UserId>,
    _hurry: Hurry,
}

/// What the exports of a server share. Clones share it.
#[derive(Debug, Clone)]
pub struct Exports {
    turns: FairLine<UserId>,
    memory: Places,
    mib: usize,
    last: LastExports,
}

impl Exports {
    /// A sixteenth of what the process may use is for what exports keep, all of them together.
    #[must_use]
    pub fn with(memory: Memory) -> Self {
        let mib = (memory.bytes() / 16).max(LEAST) / MIB;
        Self {
            turns: FairLine::new(TURNS),
            memory: Places::new(mib),
            mib,
            last: LastExports::default(),
        }
    }

    /// Waits until this account may export, on the connection that it asks on, which has to hurry from then
    /// on. Ask after it is known that it may read what it asks for.
    ///
    /// # Errors
    ///
    /// `rate_limited` if that takes too long, or too many wait.
    pub(super) async fn turn(&self, user: UserId, connection: &Haste) -> Result<Turn, AppError> {
        let place = self.turns.turn(user, PATIENCE).await?;
        Ok(Turn {
            _place: place,
            _hurry: connection.hurry(),
        })
    }

    /// What became of the last export of each.
    pub(super) fn last(&self) -> &LastExports {
        &self.last
    }

    /// Memory for one export, which has none yet.
    pub(super) fn memory(&self) -> Kept {
        Kept {
            places: self.memory.clone(),
            all: self.mib,
            held: None,
            mib: 0,
        }
    }
}

// Whoever has waited for both has half of the time left to read the tree.
const _: () =
    assert!((PATIENCE.as_secs() + PATIENCE_FOR_MEMORY.as_secs()) * 2 <= TIME_LIMIT.as_secs());

/// The memory that one export has for what it keeps, until it is dropped.
#[derive(Debug)]
pub(super) struct Kept {
    places: Places,
    /// What there is for all exports, in MiB.
    all: usize,
    held: Option<OwnedSemaphorePermit>,
    mib: usize,
}

impl Kept {
    /// As on a server that has nothing for exports.
    #[cfg(test)]
    pub(super) fn of_nothing() -> Self {
        Self {
            places: Places::new(0),
            all: 0,
            held: None,
            mib: 0,
        }
    }

    /// Takes more, so that it has `bytes` in all. It never gives any back.
    ///
    /// # Errors
    ///
    /// `conflict` for more than there is for all exports together, which no waiting helps. `rate_limited` if
    /// other exports have it now, and keep it for too long.
    pub(super) async fn grow_to(&mut self, bytes: usize) -> Result<(), AppError> {
        let wanted = bytes.div_ceil(MIB);
        if wanted <= self.mib {
            return Ok(());
        }
        if wanted > self.all {
            return Err(AppError::refused(ApiErrorCode::Conflict, TOO_MANY_PAGES));
        }
        let more = u32::try_from(wanted - self.mib).unwrap_or(u32::MAX);
        // It waits with what it has, and so may others: that ends for each of them when the time is over.
        let waited = timeout(PATIENCE_FOR_MEMORY, self.places.take(more)).await;
        let busy = || AppError::RateLimited { wait: COME_BACK };
        let mut taken = waited
            .map_err(|_elapsed| busy())?
            .map_err(|closed| AppError::Internal(closed.into()))?;
        if let Some(held) = self.held.take() {
            taken.merge(held);
        }
        self.held = Some(taken);
        self.mib = wanted;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;

    use super::super::stream::{LONGEST, TOOK_TOO_LONG};
    use super::*;
    use crate::ApiError;
    use crate::http::Taking;

    fn code(error: AppError) -> ApiErrorCode {
        ApiError::from(error).code()
    }

    #[tokio::test(start_paused = true)]
    async fn exports_share_a_sixteenth_of_the_memory_and_no_more() {
        let exports = Exports::with(Memory::from_mib(1024));
        let (mut first, mut second) = (exports.memory(), exports.memory());
        first.grow_to(40 * MIB).await.unwrap();
        // Less than it has is nothing new.
        first.grow_to(MIB).now_or_never().unwrap().unwrap();
        second.grow_to(24 * MIB).await.unwrap();
        // All of it is taken now: whoever wants more waits, and is told to come back.
        let refused = second.grow_to(24 * MIB + 1).await.unwrap_err();
        assert_eq!(code(refused), ApiErrorCode::RateLimited);
        drop(first);
        second.grow_to(64 * MIB).await.unwrap();
        // More than there is for all of them is refused at once, and in other words.
        let refused = second.grow_to(64 * MIB + 1).now_or_never().unwrap();
        assert_eq!(code(refused.unwrap_err()), ApiErrorCode::Conflict);
        drop(second);
        exports.memory().grow_to(64 * MIB).await.unwrap();
    }

    /// `docs/limits.md` tells whoever runs a server how many pages one export has, and what is said to one that
    /// has more.
    #[test]
    fn the_memory_is_as_it_is_written_down() {
        let written = include_str!("../../../../docs/limits.md");
        let words: Vec<&str> = written.split_whitespace().collect();
        let words = words.join(" ");
        assert!(words.contains(TOO_MANY_PAGES), "the words of the refusal");
        // With a title of 15 letters.
        let a_page = super::super::tree::FOR_A_PAGE + 2 * 15;
        assert!(words.contains(&format!("about {a_page} bytes a page")));
        for pages in ["10,000", "100,000", "500,000"] {
            let count: usize = pages.replace(',', "").parse().unwrap();
            let kept = match count * a_page / 100_000 {
                tenths if tenths % 10 == 0 => format!("{} MB", tenths / 10),
                tenths => format!("{}.{} MB", tenths / 10, tenths % 10),
            };
            let row = format!("| {pages} ");
            let row = written.lines().find(|line| line.starts_with(&row));
            let cells = row.unwrap().trim_matches('|').split('|');
            let cells: Vec<&str> = cells.map(str::trim).collect();
            assert_eq!(cells, [pages, &kept]);
        }
        let all = |mib: usize| Exports::with(Memory::from_mib(mib)).mib * MIB;
        assert!(words.contains("a server with 1 GiB has 64 MiB"));
        assert_eq!(all(1024), 64 * MIB);
        assert!(words.contains("one export of about 190,000 pages"));
        assert_eq!(all(1024) / a_page / 10_000, 19);
        // 2.7 GiB are enough for 500,000 pages, and 2.6 GiB are not.
        assert!(words.contains("500,000 pages needs a server with about 2.7 GiB"));
        assert!(all(2765) >= 500_000 * a_page && all(2662) < 500_000 * a_page);
        assert!(words.contains("about 10.5 GiB for the server"));
        assert!(all(10_752) >= 4 * 500_000 * a_page && all(10_240) < 4 * 500_000 * a_page);
        assert!(words.contains("at least 16 MiB"));
        assert_eq!(all(64), 16 * MIB);
        assert!(words.contains("Four exports run at a time"));
        assert!(
            words
                .contains("One export runs at a time for an account, and two more of its own wait")
        );
        assert!(words.contains("Twelve wait on a server"));
        let rooms = [TURNS.in_all, TURNS.for_each].map(|room| (room.running, room.waiting));
        assert_eq!(rooms, [(4, 12), (1, 2)]);
        assert!(words.contains("waits five seconds for them"));
        assert!(words.contains("Whoever waits longer than ten seconds"));
        assert_eq!((PATIENCE_FOR_MEMORY.as_secs(), PATIENCE.as_secs()), (5, 10));
        // How fast an export has to be taken, and for how long at most.
        let least = usize::try_from(zettel_db::files::LEAST_SPEED).unwrap();
        assert!(words.contains("Whoever takes an export has to take 16 KiB a second"));
        assert!(words.contains("whenever it has waited a minute for them in all"));
        assert_eq!((least, Taking::WINDOW.as_secs()), (16 * 1024, 60));
        assert!(words.contains("an export may take twelve hours, which is about 675 MiB"));
        let longest = usize::try_from(LONGEST.as_secs()).unwrap();
        assert_eq!((longest / 3600, least * longest / MIB), (12, 675));
        assert!(words.contains(TOOK_TOO_LONG), "the words in the log");
    }

    #[tokio::test]
    async fn a_small_server_can_export_as_well() {
        let exports = Exports::with(Memory::from_mib(256));
        exports.memory().grow_to(LEAST).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn one_account_exports_one_thing_at_a_time() {
        let exports = Exports::with(Memory::from_mib(1024));
        let (ana, ben) = (UserId::generate(), UserId::generate());
        let line = Haste::default();
        let first = exports.turn(ana, &line).await.unwrap();
        assert!(
            exports.turn(ana, &line).now_or_never().is_none(),
            "two at once"
        );
        let of_ben = exports.turn(ben, &line).now_or_never().expect("he waits");
        let refused = exports.turn(ana, &line).await.unwrap_err();
        assert_eq!(code(refused), ApiErrorCode::RateLimited);
        // Whoever hangs up gives the turn back.
        drop(first);
        exports.turn(ana, &line).now_or_never().unwrap().unwrap();
        drop(of_ben);
    }

    /// Four readers who take a byte now and then would keep everybody else from exporting for as long as they
    /// like. So a turn makes its connection hurry: the server looks at it as at a visitor's, and closes one
    /// that drips, which gives the turn to the next.
    #[tokio::test(start_paused = true)]
    async fn whoever_drips_loses_the_connection_and_the_turn() {
        const SECOND: Duration = Duration::from_secs(1);
        let least = usize::try_from(zettel_db::files::LEAST_SPEED).unwrap();
        let exports = Exports::with(Memory::from_mib(1024));
        let readers: Vec<UserId> = (0..TURNS.in_all.running)
            .map(|_| UserId::generate())
            .collect();
        let mut lines = Vec::new();
        for (number, reader) in readers.iter().enumerate() {
            let taking = Taking::new(Taking::WINDOW);
            assert!(taking.look_in().is_none(), "nobody has to hurry yet");
            let turn = exports.turn(*reader, &taking.haste()).await.unwrap();
            assert!(taking.look_in().is_some(), "an export has to be taken");
            // The first one takes what a line of 128 kbit/s carries, and the others less.
            let each_second = if number == 0 { least } else { least - 1 };
            lines.push((taking, Some(turn), each_second));
        }
        let waiting = UserId::generate();
        let other = Haste::default();
        assert!(exports.turn(waiting, &other).now_or_never().is_none());
        // What the server does with a connection: it notes how long it has waited and how much was taken, and
        // closes it when that is too little, which drops whatever answers on it.
        let window = usize::try_from(Taking::WINDOW.as_secs()).unwrap();
        for second in 1..=window {
            for (taking, turn, each_second) in &mut lines {
                if !taking.is_fast_enough(SECOND, *each_second) {
                    assert_eq!(second, window, "it is looked at after the whole window");
                    drop(turn.take());
                }
            }
        }
        let open: Vec<bool> = lines.iter().map(|(_, turn, _)| turn.is_some()).collect();
        assert_eq!(open, [true, false, false, false]);
        for (taking, turn, _) in &lines {
            assert_eq!(taking.look_in().is_some(), turn.is_some());
        }
        // The turns are free for whoever waited.
        exports
            .turn(waiting, &other)
            .now_or_never()
            .unwrap()
            .unwrap();
    }
}
