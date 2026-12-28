//! Everything that can happen, in small pieces.

use proptest::prelude::*;

use super::browser::Guard;

/// Where in a block something is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    Start,
    /// Between two words.
    Middle,
    End,
}

/// How a commit ends, and what the server hears of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Commit {
    Stored,
    /// Stored, but the answer is lost.
    StoredUnheard,
    /// Not stored, and the answer is lost.
    LostUnheard,
    Failed,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attack {
    /// Bytes that are nearly an update.
    Garbage,
    /// An update in the name of somebody else.
    Forged,
    /// An update that builds on something nobody has.
    Trap,
    /// Deletes a block without naming what is in it.
    Kill,
    /// Breaks the engine.
    Break,
    /// Asks for the client id of somebody else.
    StolenId,
    /// Deletes one letter by its name out of a text that was lost, or has been put back.
    Nibble,
    /// Adds a long text, and somebody who has not seen it deletes it.
    Large,
    /// Some sockets that join and wait.
    Crowd,
    /// Says that it puts back a lot, and sends nothing.
    Claim,
    /// Asks the API for large changes, and for some that change nothing.
    Changes,
}

/// What a program does. It remembers what it has read last, and thinks for as long as it likes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Deed {
    Read,
    /// Adds a block at the end.
    Append,
    /// Puts another word in the place of one that it has read.
    Correct,
    /// Replaces all that it has read by a block of its own.
    Rewrite,
    /// The same with one block that it has read and leaves out, in another order.
    Rearrange,
    /// Replaces whatever is there: it reads the page right before that.
    Overwrite,
    /// Comments on all the text: the server puts the mark there for it, in its own name.
    Comment,
}

/// `who` is a browser and `at` a place on the page. Both wrap around.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    Type {
        who: usize,
        at: usize,
        spot: Spot,
    },
    /// Types a single letter that is in most words, between two of them.
    Letter {
        who: usize,
        at: usize,
        spot: Spot,
    },
    /// Deletes one word, if there is one: what the guard has just put back, or any.
    Erase {
        who: usize,
        at: usize,
        rescued: bool,
    },
    Add {
        who: usize,
        at: usize,
    },
    Delete {
        who: usize,
        at: usize,
    },
    Move {
        who: usize,
        from: usize,
        to: usize,
    },
    /// The browser sends what it has collected.
    Flush {
        who: usize,
    },
    /// The browser sends everything, it is saved, and the answer arrives.
    Sync {
        who: usize,
    },
    /// Frames arrive at the server.
    Up {
        who: usize,
        frames: usize,
    },
    /// Frames arrive at the browser.
    Down {
        who: usize,
        frames: usize,
    },
    /// The socket is broken. The server does not know yet.
    Disconnect {
        who: usize,
    },
    /// The server notices one broken socket.
    Notice,
    /// The browser joins, or a joining one gets one step further.
    Join {
        who: usize,
    },
    /// All sockets break, and the server notices.
    EverybodyLeaves,
    /// The page is loaded again in the same browser.
    Reload {
        who: usize,
    },
    Guards {
        who: usize,
        guard: Guard,
    },
    /// Undoes what was typed into a text that has died, and does it again: the old letters are deleted
    /// by name, and the same words are there anew. The block has the name that the server would use.
    Again {
        who: usize,
    },
    Level {
        who: usize,
        edit: bool,
    },
    /// The saver takes a batch,
    Take,
    /// the database commits it or not,
    Commit(Commit),
    /// and the room hears of it.
    Hear,
    /// Whoever saves loses the batch and never says a word. Its commit may still come, much later.
    LoseBatch {
        late: bool,
    },
    LateCommit,
    /// The three together, and the commit takes this long.
    SlowSave {
        ms: u64,
    },
    /// An account sends far more than anybody types.
    Flood {
        updates: usize,
    },
    /// The three together.
    Save,
    /// The server does one thing that the room asked for.
    Work,
    /// A change of several blocks through the API. Its last edit may be impossible.
    Api {
        at: usize,
        is_possible: bool,
    },
    /// A program does something with the text of the page.
    Program {
        at: usize,
        deed: Deed,
    },
    Wait {
        ms: u64,
    },
    Crash,
    /// The room has a fault, and the batch it had handed out is still on its way. The next room opens past
    /// it, and everybody joins that. The database does not let that happen, and this is what is left if it did.
    RoomDies,
    /// The batch of a room that has died is stored, or not, if its numbers are taken.
    CommitOfTheDead,
    Outage {
        on: bool,
    },
    Compact,
    Clean,
    Backup,
    Restore,
    Attack {
        attack: Attack,
        at: usize,
    },
}

/// What people do with a page.
fn an_edit() -> impl Strategy<Value = Step> {
    let spot = prop_oneof![Just(Spot::Start), Just(Spot::Middle), Just(Spot::End)];
    prop_oneof![
        8 => (who(), at(), spot.clone()).prop_map(|(who, at, spot)| Step::Type { who, at, spot }),
        4 => (who(), at(), spot).prop_map(|(who, at, spot)| Step::Letter { who, at, spot }),
        3 => (who(), at(), any::<bool>())
            .prop_map(|(who, at, rescued)| Step::Erase { who, at, rescued }),
        3 => (who(), at()).prop_map(|(who, at)| Step::Add { who, at }),
        2 => (who(), at()).prop_map(|(who, at)| Step::Delete { who, at }),
        3 => (who(), at(), at()).prop_map(|(who, from, to)| Step::Move { who, from, to }),
        3 => who().prop_map(|who| Step::Flush { who }),
    ]
}

fn who() -> impl Strategy<Value = usize> {
    0..4_usize
}

fn at() -> impl Strategy<Value = usize> {
    0..6_usize
}

fn a_program() -> impl Strategy<Value = Step> {
    let deed = prop_oneof![
        4 => Just(Deed::Read),
        2 => Just(Deed::Append),
        3 => Just(Deed::Correct),
        1 => Just(Deed::Rewrite),
        2 => Just(Deed::Rearrange),
        1 => Just(Deed::Overwrite),
        2 => Just(Deed::Comment),
    ];
    (at(), deed).prop_map(|(at, deed)| Step::Program { at, deed })
}

/// A few programs beside the people, and all the rest that can happen.
pub(crate) fn a_step_among_programs() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => a_program(),
        4 => an_edit(),
        4 => who().prop_map(|who| Step::Sync { who }),
        2 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Up { who, frames }),
        2 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Down { who, frames }),
        4 => Just(Step::Save),
        3 => a_step(),
    ]
}

pub(crate) fn a_step() -> impl Strategy<Value = Step> {
    let commit = prop_oneof![
        4 => Just(Commit::Stored),
        2 => Just(Commit::StoredUnheard),
        2 => Just(Commit::LostUnheard),
        1 => Just(Commit::Failed),
        1 => Just(Commit::Locked),
    ];
    let attack = prop_oneof![
        1 => Just(Attack::Garbage),
        1 => Just(Attack::Forged),
        1 => Just(Attack::Trap),
        2 => Just(Attack::Kill),
        1 => Just(Attack::Break),
        1 => Just(Attack::StolenId),
    ];
    let editing = prop_oneof![
        22 => an_edit(),
        2 => (at(), prop::bool::weighted(0.7))
            .prop_map(|(at, is_possible)| Step::Api { at, is_possible }),
        3 => (attack, at()).prop_map(|(attack, at)| Step::Attack { attack, at }),
        3 => a_program(),
    ];
    let guard = prop_oneof![
        Just(Guard::Works),
        Just(Guard::Sleeps),
        Just(Guard::DiesAfterClaim),
        Just(Guard::SendsPart),
        Just(Guard::Lies),
    ];
    let network = prop_oneof![
        6 => who().prop_map(|who| Step::Sync { who }),
        5 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Up { who, frames }),
        5 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Down { who, frames }),
        2 => who().prop_map(|who| Step::Disconnect { who }),
        1 => Just(Step::Notice),
        5 => who().prop_map(|who| Step::Join { who }),
        1 => Just(Step::EverybodyLeaves),
        2 => who().prop_map(|who| Step::Reload { who }),
        2 => (who(), guard).prop_map(|(who, guard)| Step::Guards { who, guard }),
        2 => who().prop_map(|who| Step::Again { who }),
        3 => (who(), any::<bool>()).prop_map(|(who, edit)| Step::Level { who, edit }),
    ];
    let storing = prop_oneof![
        3 => Just(Step::Take),
        3 => commit.prop_map(Step::Commit),
        3 => Just(Step::Hear),
        4 => Just(Step::Save),
        1 => (100..30_000_u64).prop_map(|ms| Step::SlowSave { ms }),
        1 => (5..60_usize).prop_map(|updates| Step::Flood { updates }),
        2 => prop::bool::weighted(0.8).prop_map(|late| Step::LoseBatch { late }),
        2 => Just(Step::LateCommit),
        4 => Just(Step::Work),
        2 => (0..3_000_u64).prop_map(|ms| Step::Wait { ms }),
        1 => (5_000..80_000_u64).prop_map(|ms| Step::Wait { ms }),
        1 => Just(Step::Crash),
        1 => any::<bool>().prop_map(|on| Step::Outage { on }),
        1 => Just(Step::Compact),
        1 => Just(Step::Clean),
        2 => Just(Step::Backup),
        1 => Just(Step::Restore),
    ];
    prop_oneof![5 => editing, 5 => network, 4 => storing]
}

/// Little is saved, and somebody sends what makes the room keep as much as it can.
pub(crate) fn a_hostile_step() -> impl Strategy<Value = Step> {
    let attack = prop_oneof![
        3 => Just(Attack::Nibble),
        3 => Just(Attack::Large),
        2 => Just(Attack::Kill),
        1 => Just(Attack::Crowd),
        1 => Just(Attack::Claim),
        2 => Just(Attack::Changes),
        1 => Just(Attack::Break),
    ];
    let quiet = prop_oneof![
        Just(Step::Take),
        Just(Step::Commit(Commit::StoredUnheard)),
        Just(Step::Hear),
        Just(Step::Notice),
        Just(Step::Work),
        (0..12_000_u64).prop_map(|ms| Step::Wait { ms }),
    ];
    prop_oneof![
        8 => (attack, 0..60_usize).prop_map(|(attack, at)| Step::Attack { attack, at }),
        1 => (5..200_usize).prop_map(|updates| Step::Flood { updates }),
        1 => Just(Step::Save),
        2 => quiet,
        6 => a_step(),
    ]
}

/// Blocks die in which somebody has typed, the server is mostly the first to put the text back, and
/// people undo and do again what they have typed there.
pub(crate) fn a_step_of_those_who_undo() -> impl Strategy<Value = Step> {
    let guard = prop_oneof![3 => Just(Guard::Sleeps), 1 => Just(Guard::Works)];
    prop_oneof![
        8 => an_edit(),
        3 => at().prop_map(|at| Step::Attack { attack: Attack::Kill, at }),
        1 => (who(), guard).prop_map(|(who, guard)| Step::Guards { who, guard }),
        4 => who().prop_map(|who| Step::Again { who }),
        3 => who().prop_map(|who| Step::Sync { who }),
        2 => (who(), 1..3_usize).prop_map(|(who, frames)| Step::Up { who, frames }),
        2 => (who(), 1..3_usize).prop_map(|(who, frames)| Step::Down { who, frames }),
        4 => Just(Step::Save),
        2 => (1_000..12_000_u64).prop_map(|ms| Step::Wait { ms }),
        1 => a_step(),
    ]
}

/// The room dies again and again in the middle of a save, and people type and delete in the next one before that
/// save lands. No program writes there: a room that was passed takes the page for the version that it knows, so a
/// program could replace what it has not read.
pub(crate) fn a_step_of_a_dying_room() -> impl Strategy<Value = Step> {
    prop_oneof![
        10 => an_edit(),
        3 => who().prop_map(|who| Step::Flush { who }),
        4 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Up { who, frames }),
        3 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Down { who, frames }),
        3 => Just(Step::RoomDies),
        3 => Just(Step::CommitOfTheDead),
        3 => Just(Step::Save),
        2 => Just(Step::Work),
        1 => (0..12_000_u64).prop_map(|ms| Step::Wait { ms }),
        1 => who().prop_map(|who| Step::Reload { who }),
        1 => who().prop_map(|who| Step::Join { who }),
        1 => at().prop_map(|at| Step::Api { at, is_possible: true }),
        1 => prop_oneof![
            Just(Step::Take),
            Just(Step::Compact),
            Just(Step::EverybodyLeaves),
            at().prop_map(|at| Step::Attack { attack: Attack::Kill, at }),
        ],
    ]
}

/// What happens on a good day: everybody is there, and only their edits cross on the way.
pub(crate) fn a_step_of_honest_people() -> impl Strategy<Value = Step> {
    prop_oneof![
        10 => an_edit(),
        2 => who().prop_map(|who| Step::Sync { who }),
        5 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Up { who, frames }),
        5 => (who(), 1..5_usize).prop_map(|(who, frames)| Step::Down { who, frames }),
        5 => Just(Step::Save),
        1 => (5_000..60_000_u64).prop_map(|ms| Step::SlowSave { ms }),
        1 => at().prop_map(|at| Step::Attack { attack: Attack::Kill, at }),
    ]
}
