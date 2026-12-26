//! Files of our own: where they are, who may read them, and how they are replaced.

use std::fs::{self, File, Metadata};
use std::io::{self, Read as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use rustix::process::geteuid;

use crate::problem::Problem;

/// An environment variable. An empty one counts as unset.
pub(crate) fn variable(name: &str) -> Result<Option<String>, Problem> {
    let Some(value) = std::env::var_os(name) else {
        return Ok(None);
    };
    match value.into_string() {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        // The value is not repeated: it may be a token.
        Err(_value) => Err(Problem::usage(format!("{name} is not valid UTF-8"))),
    }
}

/// A folder that a variable names. The XDG specification says to ignore a relative one.
fn folder(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os(name)?);
    folder.is_absolute().then_some(folder)
}

/// `$XDG_CONFIG_HOME/ztl`
pub(crate) fn config_folder() -> Result<PathBuf, Problem> {
    let config = folder("XDG_CONFIG_HOME");
    let config = config.or_else(|| Some(folder("HOME")?.join(".config")));
    let config = config.ok_or_else(|| {
        Problem::Other("there is no folder for settings: set HOME or XDG_CONFIG_HOME".to_owned())
    })?;
    Ok(config.join("ztl"))
}

/// `$XDG_RUNTIME_DIR/ztl`, which is gone after signing out of the machine. `None` without such a folder.
pub(crate) fn runtime_folder() -> Option<PathBuf> {
    Some(folder("XDG_RUNTIME_DIR")?.join("ztl"))
}

/// Who besides the owner makes a file useless to us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guard {
    /// It holds a secret: nobody else may read it.
    Secret,
    /// It says what to run and where to go: nobody else may change it.
    Settings,
}

/// Reads one of our files. `None` if there is none.
pub(crate) fn read(path: &Path, guard: Guard) -> Result<Option<String>, Problem> {
    let shown = path.display();
    let failed = || Problem::here(format!("cannot read {shown}"));
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed()(error)),
    };
    // Of the file that is open, so that nobody can put another in its place meanwhile.
    is_ours(path, &file.metadata().map_err(failed())?, guard)?;
    // Whoever can change the folder can.
    let folder = path.parent().unwrap_or(Path::new("/"));
    let about = fs::metadata(folder).map_err(failed())?;
    is_ours(folder, &about, Guard::Settings)?;
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(failed())?;
    Ok(Some(text))
}

/// Refuses a file or a folder that somebody else has a hand in.
fn is_ours(path: &Path, about: &Metadata, guard: Guard) -> Result<(), Problem> {
    let shown = path.display();
    // What root owns, root may change anyway: some systems keep all settings that way.
    if ![geteuid().as_raw(), 0].contains(&about.uid()) {
        return Err(Problem::Other(format!(
            "{shown} belongs to somebody else, so it is not used"
        )));
    }
    let (others, may) = match guard {
        Guard::Secret => (0o077, "read"),
        Guard::Settings => (0o022, "change"),
    };
    if about.mode() & others != 0 {
        let mode = if about.is_dir() { "700" } else { "600" };
        return Err(Problem::Other(format!(
            "other people may {may} {shown}, so it is not used. Run: chmod {mode} {shown}"
        )));
    }
    Ok(())
}

/// Reads what somebody named on the command line, `-` for standard input.
pub(crate) fn input(from: &str) -> Result<String, Problem> {
    let read = if from == "-" {
        io::read_to_string(io::stdin().lock())
    } else {
        fs::read_to_string(from)
    };
    let shown = if from == "-" { "standard input" } else { from };
    read.map_err(Problem::here(format!("cannot read {shown}")))
}
