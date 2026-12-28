//! Files of our own: where they are, who may read them, and how they are replaced.

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use rustix::process::geteuid;
use uuid::Uuid;

use crate::lock::Lock;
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
    let me = geteuid().as_raw();
    is_ours(path, &file.metadata().map_err(failed())?, guard, me)?;
    // Whoever can change the folder can.
    let folder = path.parent().unwrap_or(Path::new("/"));
    let about = fs::metadata(folder).map_err(failed())?;
    is_ours(folder, &about, Guard::Settings, me)?;
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(failed())?;
    Ok(Some(text))
}

/// Makes a folder that only its owner can look into.
pub(crate) fn make(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700).create(folder)
}

/// Replaces a file as a whole, or leaves it as it was. Only its owner can read it, from the first moment.
pub(crate) fn replace(_lock: &Lock, path: &Path, text: &str) -> Result<(), Problem> {
    let (path, new) = new_beside(path);
    let written = write_new(&new, text).and_then(|()| fs::rename(&new, &path));
    if written.is_err() {
        // It may not be there. The first error is the one to tell.
        let _ = fs::remove_file(&new);
    }
    written.map_err(Problem::here(format!("cannot write {}", path.display())))
}

/// Fails if [`replace`] would.
pub(crate) fn try_writing(_lock: &Lock, path: &Path) -> Result<(), Problem> {
    let (path, new) = new_beside(path);
    let tried = write_new(&new, "").and_then(|()| fs::remove_file(&new));
    tried.map_err(Problem::here(format!("cannot write {}", path.display())))
}

/// Where a file really is, since somebody may keep it elsewhere and only link to it from here, and a name for
/// a new one next to it.
fn new_beside(path: &Path) -> (PathBuf, PathBuf) {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = path.parent().unwrap_or(Path::new("/"));
    let new = new_in(folder, "");
    (path, new)
}

/// A name for a new file in a folder, with this ending. Nobody can know it before the file is there: in a
/// folder that others write to, they could put something of theirs where a name that can be guessed will be.
pub(crate) fn new_in(folder: &Path, ending: &str) -> PathBuf {
    // The half of a UUIDv7 that does not tell the time: 62 bits that the system made up.
    let (_, random) = Uuid::now_v7().as_u64_pair();
    folder.join(format!(".new-{random:016x}{ending}"))
}

/// Makes a file that only its owner reads, from the first moment. It fails if anything has this name
/// already, a link as well, so it never writes into what was there and never where a link leads.
pub(crate) fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600).open(path)
}

fn write_new(path: &Path, text: &str) -> io::Result<()> {
    let mut file = create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Whether there was a file to remove.
pub(crate) fn remove(_lock: &Lock, path: &Path) -> Result<bool, Problem> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(Problem::here(format!("cannot remove {}", path.display()))(
            error,
        )),
    }
}

/// Refuses a file or a folder that somebody else has a hand in.
fn is_ours(path: &Path, about: &Metadata, guard: Guard, me: u32) -> Result<(), Problem> {
    let shown = path.display();
    // What root owns, root may change anyway: some systems keep all settings that way.
    if ![me, 0].contains(&about.uid()) {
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

/// The same for a secret on one line. An editor and `echo` end a file with a line break that nobody means.
pub(crate) fn secret(from: &str) -> Result<String, Problem> {
    let text = input(from)?;
    let line = text.strip_suffix('\n').unwrap_or(&text);
    Ok(line.strip_suffix('\r').unwrap_or(line).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_somebody_else_is_refused() {
        // A file that belongs to whoever runs this.
        let path = std::env::current_exe().unwrap();
        let about = fs::metadata(&path).unwrap();
        let (guard, owner) = (Guard::Settings, about.uid());
        let refused = |me| match is_ours(&path, &about, guard, me) {
            Err(problem) => problem.to_string().contains("belongs to somebody else"),
            Ok(()) => false,
        };
        assert!(!refused(owner));
        // What root owns is fine for everybody.
        assert_eq!(refused(owner + 1), owner != 0);
    }
}
