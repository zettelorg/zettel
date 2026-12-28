//! Whoever sends or reads a file more slowly than any client that a test has at hand.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use zettel_api::{FileId, PageId};
use zettel_e2e::Member;

/// A connection of its own, with a request about files or for an export.
pub(crate) struct Slow {
    stream: BufReader<TcpStream>,
}

impl Slow {
    async fn ask(who: &Member, method: &str, rest: &str, more: &str) -> Result<Self> {
        let address = who.person().server().strip_prefix("http://");
        let mut stream = TcpStream::connect(address.context("not http")?).await?;
        let (name, value) = who.person().credential().context("nobody is signed in")?;
        let head = format!(
            "{method} /api/workspaces/{}/{rest} HTTP/1.1\r\nhost: localhost\r\n{name}: {value}\r\n\
             sec-fetch-site: same-origin\r\n{more}\r\n",
            who.workspace().0
        );
        stream.write_all(head.as_bytes()).await?;
        Ok(Self {
            stream: BufReader::with_capacity(1024, stream),
        })
    }

    /// Says that a file of `size` bytes comes, and sends nothing of it yet.
    pub(crate) async fn upload(who: &Member, page: PageId, size: usize) -> Result<Self> {
        let rest = format!("pages/{}/files?name=slow.bin", page.0);
        Self::ask(who, "POST", &rest, &format!("content-length: {size}\r\n")).await
    }

    /// The same for the archive of an import.
    pub(crate) async fn import(who: &Member, size: usize) -> Result<Self> {
        let length = format!("content-length: {size}\r\n");
        Self::ask(who, "POST", "imports?name=slow.zip", &length).await
    }

    /// Asks for a file, and reads nothing of it yet. As with a proxy, the connection is for this file alone.
    pub(crate) async fn download(who: &Member, page: PageId, file: FileId) -> Result<Self> {
        let rest = format!("pages/{}/files/{}", page.0, file.0);
        Self::ask(who, "GET", &rest, "connection: close\r\n").await
    }

    /// Asks for all pages as files in one archive, and reads nothing of it yet.
    pub(crate) async fn export(who: &Member) -> Result<Self> {
        Self::ask(who, "GET", "export", "connection: close\r\n").await
    }

    /// Reads all that is left of the answer. How many bytes that were.
    pub(crate) async fn rest(&mut self) -> Result<usize> {
        Ok(self.stream.read_to_end(&mut Vec::new()).await?)
    }

    pub(crate) async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.stream.write_all(bytes).await?)
    }

    /// The status of the answer. Fails if the connection ends without one, or there is none for long.
    pub(crate) async fn status(&mut self) -> Result<u16> {
        let mut line = String::new();
        let read = self.stream.read_line(&mut line);
        tokio::time::timeout(Duration::from_secs(60), read).await??;
        let status = line
            .split(' ')
            .nth(1)
            .with_context(|| format!("no answer: {line:?}"))?;
        Ok(status.parse()?)
    }

    /// Reads four megabytes a second at most, until the other side ends it, or there were `most`. Returns how
    /// many there were.
    pub(crate) async fn trickle(&mut self, most: usize) -> Result<usize> {
        let mut buffer = vec![0; 64 * 1024];
        let mut got = 0;
        while got < most {
            match self.stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => got += count,
            }
            // The pace is what this is about. Nothing is waited for.
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        Ok(got)
    }
}
