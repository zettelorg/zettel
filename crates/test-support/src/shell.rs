//! Running `ztl` as somebody does who sits at a shell: in a home folder and with variables of their own,
//! and with nothing else that this machine has.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use std::{fs, io};

use anyhow::{Context as _, Result};
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

/// How long to wait for a program. It takes far less than a second, but the first start after a build reads
/// some 100 MB from a disk that others may be writing to.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// What a run left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// What it said. It ended with this code, and wrote no result.
    ///
    /// # Panics
    ///
    /// If it did not.
    #[track_caller]
    pub fn failed(&self, code: i32) -> &str {
        assert_eq!((self.code, self.out.as_str()), (code, ""), "{self:?}");
        &self.err
    }

    /// Its result. It ended well and had nothing to say besides.
    ///
    /// # Panics
    ///
    /// If it did not.
    #[track_caller]
    pub fn printed(&self) -> &str {
        assert_eq!((self.code, self.err.as_str()), (0, ""), "{self:?}");
        &self.out
    }
}

/// A shell in a new home folder, which goes when this is dropped.
#[derive(Debug)]
pub struct Shell {
    program: PathBuf,
    folder: PathBuf,
    variables: Vec<(String, String)>,
}

impl Shell {
    /// For somebody whose `ztl` is `program`. The home folder is made inside `within`.
    ///
    /// # Errors
    ///
    /// Fails if the folder cannot be made.
    pub fn new(program: impl Into<PathBuf>, within: &Path) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let shell = Self {
            program: program.into(),
            folder: within.join(format!("home-{}-{next}", std::process::id())),
            variables: Vec::new(),
        };
        for inner in ["config/ztl", "run/ztl"] {
            fs::create_dir_all(shell.path(inner))?;
            // Whatever the umask is here.
            shell.allow(inner, 0o700)?;
        }
        Ok(shell)
    }

    #[must_use]
    pub fn set(mut self, name: &str, value: &str) -> Self {
        self.variables.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Where something in the home folder is.
    #[must_use]
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Changes who may read a file or folder of the home folder.
    ///
    /// # Errors
    ///
    /// Fails if there is no such file.
    pub fn allow(&self, name: &str, mode: u32) -> io::Result<()> {
        fs::set_permissions(self.path(name), fs::Permissions::from_mode(mode))
    }

    /// Writes a file that only its owner can read.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn write_secret(&self, name: &str, content: &str) -> io::Result<()> {
        fs::write(self.path(name), content)?;
        self.allow(name, 0o600)
    }

    /// Everything that a program finds in its environment.
    #[must_use]
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        let own = [
            ("HOME", ""),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_RUNTIME_DIR", "run"),
        ];
        let folders = own.map(|(name, inner)| (name.into(), self.path(inner).into()));
        let path = std::env::var_os("PATH").map(|path| ("PATH".into(), path));
        let set = self.variables.iter();
        let set = set.map(|(name, value)| (name.into(), value.into()));
        folders.into_iter().chain(path).chain(set).collect()
    }

    /// Runs `ztl` with the words of `line`. See [`Shell::finish`].
    ///
    /// # Errors
    ///
    /// Fails as [`Shell::finish`] does.
    pub async fn run(&self, line: &str) -> Result<Ran> {
        self.run_with(line, "").await
    }

    /// The same with something at its standard input.
    ///
    /// # Errors
    ///
    /// Fails as [`Shell::finish`] does.
    pub async fn run_with(&self, line: &str, input: &str) -> Result<Ran> {
        let words: Vec<&str> = line.split_whitespace().collect();
        self.run_words(&words, input).await
    }

    /// Runs `ztl` with exactly these arguments, which may have spaces in them.
    ///
    /// # Errors
    ///
    /// Fails as [`Shell::finish`] does.
    pub async fn run_words(&self, words: &[&str], input: &str) -> Result<Ran> {
        self.finish(&mut self.command(words), input).await
    }

    /// `ztl` with these arguments, in this shell, for whoever goes on talking to it.
    #[must_use]
    pub fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(words)
            .env_clear()
            .envs(self.environment())
            .kill_on_drop(true);
        command
    }

    /// Runs `command` in this shell, with `input` in a pipe, until it ends by itself.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be started, takes too long, or is killed.
    pub async fn finish(&self, command: &mut Command, input: &str) -> Result<Ran> {
        let mut child = command
            .env_clear()
            .envs(self.environment())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().context("no standard input")?;
        // It may have ended without reading.
        let _ = stdin.write_all(input.as_bytes()).await;
        drop(stdin);
        let ended = tokio::time::timeout(PATIENCE, child.wait_with_output()).await;
        let output = ended.context("the program does not end")??;
        Ok(Ran {
            code: output.status.code().context("the program was killed")?,
            out: String::from_utf8(output.stdout)?,
            err: String::from_utf8(output.stderr)?,
        })
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}
