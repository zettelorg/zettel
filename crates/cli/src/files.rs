//! Files of our own: where they are, who may read them, and how they are replaced.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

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
    let mode = file.metadata().map_err(failed())?.mode();
    let (others, may) = match guard {
        Guard::Secret => (0o077, "read"),
        Guard::Settings => (0o022, "change"),
    };
    if mode & others != 0 {
        return Err(Problem::Other(format!(
            "other people may {may} {shown}, so it is not used. Run: chmod 600 {shown}"
        )));
    }
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(failed())?;
    Ok(Some(text))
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
