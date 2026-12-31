//! Beginning once more with one variable more, for the model behind search by meaning.
//!
//! The library that runs the model starts a thread for each core of the machine when the model is opened, and none of them
//! has anything to do afterwards. It asks one variable how many there should be. A program can change its own environment
//! only as long as it has a single thread, and in Rust not without `unsafe`. It can replace itself, though: the same
//! program, with the same process id, the same files and the same arguments.

use std::ffi::OsStr;

/// For a server that is to use the model, unless somebody has said how many threads there should be. If it cannot be done,
/// the server goes on as it is, with those threads.
#[cfg(unix)]
pub(crate) fn begin_again_with_one() {
    use std::os::unix::process::CommandExt as _;

    let is_on = |value: &OsStr| matches!(value.to_str().map(str::trim), Some("on" | "true"));
    let is_server = std::env::args_os().len() == 1;
    let is_on = std::env::var_os("ZETTEL_MEANING").is_some_and(|value| is_on(&value));
    if !is_server || !is_on || std::env::var_os("RTEN_NUM_THREADS").is_some() {
        return;
    }
    if let Ok(program) = std::env::current_exe() {
        // It only returns if it has failed.
        let _failed = std::process::Command::new(program)
            .env("RTEN_NUM_THREADS", "1")
            .exec();
    }
}

#[cfg(not(unix))]
pub(crate) fn begin_again_with_one() {}
