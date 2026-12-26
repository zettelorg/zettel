//! Files sent to the real binary over real connections: slow ones, broken ones, and a server that ends in the
//! middle.

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use reqwest::header::{COOKIE, RANGE};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::net::TcpStream;
use tokio::process::{Child, ChildStdout, Command};
use zettel_api::{ApiErrorBody, ApiErrorCode, FileId, PageId, StoredFile};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

const CHUNK: usize = 256 * 1024;

/// The binary as somebody runs it.
struct Zettel {
    process: Child,
    address: SocketAddr,
    /// Open for as long as it runs.
    _log: Lines<BufReader<ChildStdout>>,
}

impl Zettel {
    async fn start(db: &TestDb) -> Result<Self> {
        let mut process = Command::new(env!("CARGO_BIN_EXE_zettel"))
            .env_clear()
            .env("DATABASE_URL", db.url())
            .env("ZETTEL_BIND", "127.0.0.1:0")
            // Over HTTPS the session cookie has another name.
            .env("ZETTEL_PUBLIC_URL", "http://localhost:8080")
            .env("RUST_LOG", "info")
            .env("NO_COLOR", "1")
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut log = BufReader::new(process.stdout.take().context("no log")?).lines();
        loop {
            let line = log.next_line().await?.context("it did not start")?;
            if let Some((_, address)) = line.split_once("listening addr=") {
                let address = address.trim().parse()?;
                return Ok(Self {
                    process,
                    address,
                    _log: log,
                });
            }
        }
    }

    async fn signal(&self, name: &str) -> Result<()> {
        let pid = self.process.id().context("it has ended")?.to_string();
        let told = Command::new("kill").args([name, &pid]).status().await?;
        ensure!(told.success(), "cannot send {name}");
        Ok(())
    }
}

struct Rig {
    db: TestDb,
    world: World,
    pages: PageWorld,
    zettel: Zettel,
    client: Client,
}

impl Rig {
    async fn start() -> Result<Self> {
        zettel_tls::use_ring();
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        Ok(Self {
            pages: PageWorld::create(&db, &world.a).await?,
            zettel: Zettel::start(&db).await?,
            client: Client::new(),
            world,
            db,
        })
    }

    fn files(&self, page: PageId) -> String {
        format!(
            "/api/workspaces/{}/pages/{}/files",
            self.world.a.id.0, page.0
        )
    }

    fn call(&self, who: &Actor, method: Method, path: &str) -> RequestBuilder {
        let url = format!("http://{}{path}", self.zettel.address);
        let request = self.client.request(method, url);
        request
            .header(COOKIE, who.cookie())
            .header("sec-fetch-site", "same-origin")
    }

    async fn upload(&self, who: &Actor, page: PageId, bytes: Vec<u8>) -> Result<reqwest::Response> {
        let path = format!("{}?name=whole.bin", self.files(page));
        Ok(self
            .call(who, Method::POST, &path)
            .body(bytes)
            .send()
            .await?)
    }

    async fn listed(&self, who: &Actor, page: PageId) -> Result<Vec<StoredFile>> {
        let list = self
            .call(who, Method::GET, &self.files(page))
            .send()
            .await?;
        Ok(list.error_for_status()?.json().await?)
    }

    async fn download(&self, who: &Actor, page: PageId, file: FileId) -> Result<Vec<u8>> {
        let path = format!("{}/{}", self.files(page), file.0);
        let got = self.call(who, Method::GET, &path).send().await?;
        Ok(got.error_for_status()?.bytes().await?.to_vec())
    }

    /// Says that a file of `size` bytes comes, and sends nothing of it yet.
    async fn begin(&self, who: &Actor, page: PageId, size: usize) -> Result<Slow> {
        let mut stream = TcpStream::connect(self.zettel.address).await?;
        let head = format!(
            "POST {}?name=slow.bin HTTP/1.1\r\nHost: localhost\r\nCookie: {}\r\n\
             Sec-Fetch-Site: same-origin\r\nContent-Length: {size}\r\n\r\n",
            self.files(page),
            who.cookie()
        );
        stream.write_all(head.as_bytes()).await?;
        Ok(Slow { stream })
    }

    async fn one(&self, sql: &'static str) -> Result<String> {
        let mut rows = self.db.texts(sql, &[]).await?;
        rows.pop().flatten().context("no answer")
    }

    /// How many uploads have their room.
    async fn under_way(&self) -> Result<String> {
        self.one("SELECT count(*)::text FROM blobs WHERE state = 'uploading'")
            .await
    }

    async fn chunks(&self) -> Result<String> {
        self.one("SELECT count(*)::text FROM blob_chunks").await
    }

    async fn close(mut self) -> Result<()> {
        self.zettel.process.kill().await?;
        self.db.close().await
    }
}

/// An upload over a connection of its own.
struct Slow {
    stream: TcpStream,
}

impl Slow {
    async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.stream.write_all(bytes).await?)
    }

    /// The first line of the answer.
    async fn status(&mut self) -> Result<String> {
        let mut line = String::new();
        let mut answer = BufReader::new(&mut self.stream);
        answer.read_line(&mut line).await?;
        Ok(line.trim_end().to_owned())
    }
}

fn content(size: usize) -> Vec<u8> {
    (0_u32..).flat_map(u32::to_le_bytes).take(size).collect()
}

/// Waits until `value` is `wanted`.
async fn becomes(wanted: &str, value: impl AsyncFn() -> Result<String>) -> Result<()> {
    let began = Instant::now();
    loop {
        let is = value().await?;
        if is == wanted {
            return Ok(());
        }
        ensure!(
            began.elapsed() < Duration::from_secs(10),
            "{is} and not {wanted}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

const QUICK: Duration = Duration::from_secs(2);

#[tokio::test]
async fn a_file_comes_back_as_it_was_sent() -> Result<()> {
    let rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let sent = content(5 * CHUNK + 77);
    let answer = rig.upload(member, page, sent.clone()).await?;
    assert_eq!(answer.status(), StatusCode::CREATED);
    let file: StoredFile = answer.json().await?;
    assert_eq!(rig.listed(member, page).await?, std::slice::from_ref(&file));
    assert!(rig.download(member, page, file.id).await? == sent);
    let path = format!("{}/{}", rig.files(page), file.id.0);
    let part = rig
        .call(member, Method::GET, &path)
        .header(RANGE, "bytes=-78");
    let part = part.send().await?;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert!(sent.ends_with(&part.bytes().await?));
    rig.close().await
}

/// A person with a bad connection drops a folder on a page.
#[tokio::test]
async fn slow_uploads_hold_up_neither_their_sender_nor_anybody_else() -> Result<()> {
    let rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let sent = content(1000);
    let mut slow = Vec::new();
    for _ in 0..8 {
        let mut upload = rig.begin(member, page, sent.len()).await?;
        upload.send(&sent[..500]).await?;
        slow.push(upload);
    }
    // Three have their turn, and the others none of the room.
    becomes("3", async || rig.under_way().await).await?;
    let others = async {
        for who in [member, &rig.world.a.owner] {
            rig.listed(who, page).await?;
        }
        let answer = rig.upload(&rig.world.a.owner, page, content(CHUNK)).await?;
        assert_eq!(answer.status(), StatusCode::CREATED);
        anyhow::Ok(())
    };
    tokio::time::timeout(QUICK, others).await??;
    assert_eq!(rig.under_way().await?, "3");
    // Everybody gets there in the end, in whatever order they send the rest.
    for upload in slow.iter_mut().rev() {
        upload.send(&sent[500..]).await?;
    }
    for upload in &mut slow {
        assert_eq!(upload.status().await?, "HTTP/1.1 201 Created");
    }
    assert_eq!(rig.listed(member, page).await?.len(), 9);
    becomes("0", async || rig.under_way().await).await?;
    // Eight times the same.
    assert_eq!(rig.chunks().await?, "2");
    rig.close().await
}

#[tokio::test]
async fn an_upload_that_breaks_off_leaves_nothing() -> Result<()> {
    let rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let mut broken = rig.begin(member, page, 10 * CHUNK).await?;
    broken.send(&content(3 * CHUNK + 9)).await?;
    becomes("3", async || rig.chunks().await).await?;
    drop(broken);
    becomes("0", async || rig.under_way().await).await?;
    assert_eq!(rig.chunks().await?, "0");
    assert!(rig.listed(member, page).await?.is_empty());
    rig.close().await
}

/// Many programs send all of a file before they look at the answer.
#[tokio::test]
async fn whoever_sends_too_much_is_told_so() -> Result<()> {
    let rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let limit = "UPDATE instance_settings SET max_file_bytes = 1048576";
    rig.db.run(limit, &[]).await?;
    for _ in 0..5 {
        let answer = rig.upload(member, page, vec![7; 20 * 1024 * 1024]).await?;
        assert_eq!(answer.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let error: ApiErrorBody = answer.json().await?;
        assert_eq!(error.code, ApiErrorCode::PayloadTooLarge);
    }
    rig.close().await
}

#[tokio::test]
async fn a_server_that_is_killed_leaves_no_half_file_and_the_next_one_cleans_up() -> Result<()> {
    let mut rig = Rig::start().await?;
    let page = rig.pages.root;
    let whole = rig
        .upload(&rig.world.a.member, page, content(CHUNK + 1))
        .await?;
    let whole: StoredFile = whole.json().await?;
    let mut upload = rig.begin(&rig.world.a.member, page, 10 * CHUNK).await?;
    upload.send(&content(4 * CHUNK)).await?;
    // Two of the first file.
    becomes("6", async || rig.chunks().await).await?;
    rig.zettel.signal("-KILL").await?;
    rig.zettel.process.wait().await?;

    rig.zettel = Zettel::start(&rig.db).await?;
    let member = &rig.world.a.member;
    // Stored before the crash, although no single chunk of it waited for the disk.
    assert_eq!(
        rig.listed(member, page).await?,
        std::slice::from_ref(&whole)
    );
    assert!(rig.download(member, page, whole.id).await? == content(CHUNK + 1));
    // It could be somebody's who is still sending, to another server.
    assert_eq!(rig.under_way().await?, "1");
    let age = "UPDATE blobs SET created_at = now() - interval '25 hours'";
    rig.db.run(age, &[]).await?;
    rig.zettel.process.kill().await?;
    rig.zettel = Zettel::start(&rig.db).await?;
    becomes("0", async || rig.under_way().await).await?;
    assert_eq!(rig.chunks().await?, "2");
    let member = &rig.world.a.member;
    assert!(rig.download(member, page, whole.id).await? == content(CHUNK + 1));
    rig.close().await
}

#[tokio::test]
async fn a_server_that_is_told_to_stop_gives_uploads_up_in_time() -> Result<()> {
    let mut rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let sent = content(2 * CHUNK);
    let mut nearly = rig.begin(member, page, sent.len()).await?;
    nearly.send(&sent[..CHUNK]).await?;
    let mut endless = rig.begin(member, page, 10 * CHUNK).await?;
    endless.send(&content(3 * CHUNK)).await?;
    becomes("4", async || rig.chunks().await).await?;
    let began = Instant::now();
    rig.zettel.signal("-TERM").await?;
    let is_closed = async || {
        Ok(TcpStream::connect(rig.zettel.address)
            .await
            .is_err()
            .to_string())
    };
    becomes("true", is_closed).await?;
    // One that is about to end can do so.
    nearly.send(&sent[CHUNK..]).await?;
    assert_eq!(nearly.status().await?, "HTTP/1.1 201 Created");
    assert_eq!(endless.status().await?, "HTTP/1.1 503 Service Unavailable");
    let ended = tokio::time::timeout(Duration::from_secs(10), rig.zettel.process.wait()).await??;
    assert!(ended.success(), "{ended:?}");
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(
        (rig.under_way().await?, rig.chunks().await?),
        ("0".into(), "2".into())
    );
    rig.db.close().await
}

/// Somebody who opens a video and pauses it.
#[tokio::test]
async fn a_download_that_nobody_reads_holds_up_nothing() -> Result<()> {
    let rig = Rig::start().await?;
    let (member, page) = (&rig.world.a.member, rig.pages.root);
    let sent = content(40 * CHUNK);
    let file: StoredFile = rig.upload(member, page, sent.clone()).await?.json().await?;
    let mut paused = Vec::new();
    // More than there are connections to the database.
    for _ in 0..40 {
        let mut stream = TcpStream::connect(rig.zettel.address).await?;
        let head = format!(
            "GET {}/{} HTTP/1.1\r\nHost: localhost\r\nCookie: {}\r\n\r\n",
            rig.files(page),
            file.id.0,
            member.cookie()
        );
        stream.write_all(head.as_bytes()).await?;
        let mut first = [0; 8];
        stream.read_exact(&mut first).await?;
        assert_eq!(&first, b"HTTP/1.1");
        paused.push(stream);
    }
    let others = async {
        for _ in 0..10 {
            rig.listed(member, page).await?;
        }
        assert!(rig.download(&rig.world.a.owner, page, file.id).await? == sent);
        anyhow::Ok(())
    };
    tokio::time::timeout(2 * QUICK, others).await??;
    drop(paused);
    rig.close().await
}
