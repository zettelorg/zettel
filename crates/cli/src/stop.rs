//! Ending when somebody else ends the program.

use std::io;

use tokio::runtime::Builder;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::oneshot;

use crate::exit::Exit;
use crate::terminal;

/// Does the work on a thread of its own, wherever it blocks, and stops waiting for it when the program is
/// told to end. The terminal then shows again what is typed.
pub(crate) fn unless_stopped(work: impl FnOnce() -> Exit + Send + 'static) -> Exit {
    let exit = wait(work).unwrap_or(Exit::Other);
    terminal::restore();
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

/// Ctrl-C ends the program without us, and a script can have it ignored. Only once something was hidden is
/// there anything to put back.
async fn interrupted() -> io::Result<Exit> {
    terminal::HIDES.notified().await;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let _ = terminal::LISTENS.set(());
    interrupt.recv().await;
    Ok(Exit::Interrupted)
}
