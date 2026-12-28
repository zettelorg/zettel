//! Ending when somebody else ends the program.

use std::io;
use std::sync::OnceLock;

use tokio::runtime::Builder;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{Notify, oneshot};

use crate::exit::Exit;
use crate::{files, terminal};

/// Says that something is about to be made that must not stay when the program ends.
static UNDOES: Notify = Notify::const_new();

/// Set once somebody waits for Ctrl-C. One that came before that would end the program with nothing undone.
static LISTENS: OnceLock<()> = OnceLock::new();

/// Has Ctrl-C tell us from now on, and comes back when it does. Call it before you make what must not stay
/// when the program ends: a terminal that hides what is typed, a file that is not whole.
pub(crate) fn listen() {
    UNDOES.notify_one();
    LISTENS.wait();
}

/// For a test, in which nobody waits for a signal.
#[cfg(test)]
pub(crate) fn nobody_stops_a_test() {
    let _ = LISTENS.set(());
}

/// Does the work on a thread of its own, wherever it blocks, and stops waiting for it when the program is
/// told to end. The terminal then shows again what is typed, and a file that is not whole is gone.
pub(crate) fn unless_stopped(work: impl FnOnce() -> Exit + Send + 'static) -> Exit {
    let exit = wait(work).unwrap_or(Exit::Other);
    terminal::restore();
    files::remove_parts();
    exit
}

fn wait(work: impl FnOnce() -> Exit + Send + 'static) -> io::Result<Exit> {
    let runtime = Builder::new_current_thread().enable_io().build()?;
    runtime.block_on(async {
        // Before the work begins, which may hide what is typed.
        let mut stopped = signal(SignalKind::terminate())?;
        let (tell, done) = oneshot::channel();
        std::thread::spawn(move || {
            // Nobody listens any more if the program has been stopped.
            let _ = tell.send(work());
        });
        tokio::select! {
            done = done => done.map_err(io::Error::other),
            _ = stopped.recv() => Ok(Exit::Stopped),
            interrupted = interrupted() => interrupted,
        }
    })
}

/// Ctrl-C ends the program without us, and a script can have it ignored. Only once something was made that
/// must not stay is there anything to undo: see [`listen`].
async fn interrupted() -> io::Result<Exit> {
    UNDOES.notified().await;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let _ = LISTENS.set(());
    interrupt.recv().await;
    Ok(Exit::Interrupted)
}
