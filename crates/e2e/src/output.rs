//! What a program writes, line by line.

use std::io::Write as _;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use tokio::io::{AsyncBufReadExt as _, AsyncRead, BufReader};
use tokio::process::Child;
use tokio::sync::watch;
use tokio::task::JoinSet;

/// How long to wait for a line. Longer than anything takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(30);

/// Both outputs of a running program, in the order in which they arrive.
#[derive(Debug)]
pub(crate) struct Output {
    lines: watch::Receiver<Vec<String>>,
    _reading: JoinSet<()>,
}

impl Output {
    pub(crate) fn of(child: &mut Child) -> Result<Self> {
        let (write, lines) = watch::channel(Vec::new());
        let mut reading = JoinSet::new();
        reading.spawn(read(
            child.stdout.take().context("no stdout")?,
            write.clone(),
        ));
        reading.spawn(read(child.stderr.take().context("no stderr")?, write));
        Ok(Self {
            lines,
            _reading: reading,
        })
    }

    /// What `find` makes of the first line that it makes something of.
    pub(crate) async fn line<T>(&self, find: impl Fn(&str) -> Option<T>) -> Result<T> {
        let look = |lines: &Vec<String>| lines.iter().find_map(|line| find(line));
        let mut lines = self.lines.clone();
        let found = lines.wait_for(|lines| look(lines).is_some());
        let found = match tokio::time::timeout(PATIENCE, found).await {
            Ok(Ok(lines)) => look(&lines),
            // It has written everything it ever will.
            Ok(Err(_)) => None,
            Err(_) => return Err(anyhow!("it never said so:\n{}", self.all())),
        };
        found.with_context(|| format!("it ended without saying so:\n{}", self.all()))
    }

    pub(crate) fn all(&self) -> String {
        self.lines.borrow().join("\n")
    }

    /// For whoever reads why a test failed.
    pub(crate) fn show(&self, whose: &str) {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "--- {whose} wrote:\n{}\n---", self.all());
    }
}

async fn read(output: impl AsyncRead + Unpin, write: watch::Sender<Vec<String>>) {
    let mut lines = BufReader::new(output).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        write.send_modify(|all| all.push(line));
    }
}
