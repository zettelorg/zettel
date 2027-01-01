//! Beginning once more with one variable more, for the model behind search by meaning.
//!
//! The library that runs the model starts a thread for each core of the machine when the model is opened, and none of them
//! has anything to do afterwards. It asks one variable how many there should be. A program can change its own environment
//! only as long as it has a single thread, and in Rust not without `unsafe`. It can replace itself, though: the same
//! program, with the same process id, the same files and the same arguments.

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::Command;

    use anyhow::Context as _;

    const AGAIN: &str = "the server could not begin once more with RTEN_NUM_THREADS=1, which it needs for search by \
                         meaning. Set that variable yourself, or ZETTEL_MEANING=off, and it need not";

    /// For a server that is to use the model, unless somebody has said how many threads there should be.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be done. **The server must not go on then**: what Rust does before it replaces a program has made a
    /// closed pipe deadly for this one, and the next line of the log could end it.
    pub(crate) fn begin_again_with_one() -> anyhow::Result<()> {
        let is_server = std::env::args_os().len() == 1;
        let (meaning, model, threads) = (
            std::env::var_os("ZETTEL_MEANING"),
            std::env::var_os("ZETTEL_MEANING_MODEL"),
            std::env::var_os("RTEN_NUM_THREADS"),
        );
        if !is_server || !is_needed(meaning.as_deref(), model.as_deref(), threads.as_deref()) {
            return Ok(());
        }
        replace_with(&std::env::current_exe().context(AGAIN)?)
    }

    /// An empty variable counts as one that is not set, as everywhere.
    fn is_needed(meaning: Option<&OsStr>, model: Option<&OsStr>, threads: Option<&OsStr>) -> bool {
        let is_set = |value: &OsStr| value.to_str().is_none_or(|value| !value.trim().is_empty());
        let is_off = |value: &OsStr| matches!(value.to_str().map(str::trim), Some("off" | "false"));
        model.is_some_and(is_set) && !threads.is_some_and(is_set) && !meaning.is_some_and(is_off)
    }

    /// It only returns if it has failed.
    fn replace_with(program: &Path) -> anyhow::Result<()> {
        let failed = Command::new(program).env("RTEN_NUM_THREADS", "1").exec();
        Err(failed).context(AGAIN)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_empty_variable_is_one_that_is_not_set() {
            let is_needed = |[meaning, model, threads]: [&str; 3]| {
                is_needed(
                    Some(OsStr::new(meaning)),
                    Some(OsStr::new(model)),
                    Some(OsStr::new(threads)),
                )
            };
            assert!(is_needed(["", "/model", ""]) && is_needed(["on", "/model", " "]));
            assert!(!is_needed(["", "", ""]) && !is_needed(["on", " ", ""]));
            assert!(!is_needed(["", "/model", "4"]) && !is_needed(["off", "/model", ""]));
            assert!(super::is_needed(None, Some(OsStr::new("/model")), None));
            assert!(!super::is_needed(None, None, None));
        }

        #[test]
        fn whoever_cannot_begin_again_ends_and_says_what_to_do() {
            let error = replace_with(Path::new("/no/such/program")).unwrap_err();
            let error = format!("{error:#}");
            assert!(error.contains("Set that variable yourself"), "{error}");
            assert!(error.contains("No such file"), "{error}");
        }
    }
}

#[cfg(unix)]
pub(crate) use unix::begin_again_with_one;

#[cfg(not(unix))]
pub(crate) fn begin_again_with_one() -> anyhow::Result<()> {
    Ok(())
}
