//! A server to talk to, a home folder, and the program.

use std::fs;
use std::io::{Read as _, Write as _};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use zettel_test_support::wait_until;

use axum::Router;
use axum::body::{Bytes, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use rustix::process::Signal;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::net::TcpListener;
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::task::JoinSet;
pub(crate) use zettel_test_support::shell::Ran;
use zettel_test_support::shell::{PATIENCE, Shell};

pub(crate) const ID: &str = "0192f3a4-5b6c-7d8e-9f00-112233445566";
/// Well-formed, and good for nothing.
pub(crate) const SESSION: &str = "abababababababababababababababababababababababababababababababab";

pub(crate) fn token() -> String {
    let token = zettel_api::ApiTokenSecret::from_bytes(&[7; 32]);
    token.expose().to_owned()
}

/// A request as it arrived.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    /// `GET /api/info?a=b`
    pub(crate) line: String,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
}

impl Seen {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }
}

/// A server on this machine.
pub(crate) struct Fake {
    pub(crate) address: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    _serving: JoinSet<()>,
}

impl Fake {
    /// Answers with what `answer` makes of the request and of how many came before.
    pub(crate) async fn start(
        answer: impl Fn(&Seen, usize) -> Response + Clone + Send + Sync + 'static,
    ) -> Self {
        Self::start_slow(move |request, before| std::future::ready(answer(&request, before))).await
    }

    /// The same for answers that take their time.
    pub(crate) async fn start_slow<F: Future<Output = Response> + Send>(
        answer: impl Fn(Seen, usize) -> F + Clone + Send + Sync + 'static,
    ) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let router = Router::new().fallback(move |request: Request| {
            let (log, answer) = (Arc::clone(&log), answer.clone());
            async move {
                let (parts, body) = request.into_parts();
                let body: Bytes = to_bytes(body, usize::MAX).await.unwrap();
                let request = Seen {
                    line: format!("{} {}", parts.method, parts.uri),
                    headers: parts.headers,
                    body: String::from_utf8_lossy(&body).into_owned(),
                };
                let before = {
                    let mut log = log.lock().unwrap();
                    log.push(request.clone());
                    log.len() - 1
                };
                answer(request, before).await
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let mut serving = JoinSet::new();
        serving.spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            address,
            seen,
            _serving: serving,
        }
    }

    /// The same answer to everything.
    pub(crate) async fn always(status: u16, body: &'static str) -> Self {
        Self::start(move |_, _| json(status, body)).await
    }

    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// What was asked of it besides reading.
    pub(crate) fn changes(&self) -> Vec<Seen> {
        let mut seen = self.seen();
        seen.retain(|request| !request.line.starts_with("GET "));
        seen
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.seen()
            .into_iter()
            .map(|request| request.line)
            .collect()
    }
}

/// A pause that nobody waits for.
pub(crate) const FOR_LONG: [(header::HeaderName, &str); 1] = [(header::RETRY_AFTER, "600")];

pub(crate) fn json(status: u16, body: &str) -> Response {
    let status = StatusCode::from_u16(status).unwrap();
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status, kind, body.to_owned()).into_response()
}

pub(crate) fn error(status: u16, code: &str, message: &str, field: Option<&str>) -> Response {
    let field = field.map_or("null".to_owned(), |field| format!("{field:?}"));
    json(
        status,
        &format!(r#"{{"code":{code:?},"message":{message:?},"field":{field}}}"#),
    )
}

/// The answer about a token, as the server writes it.
pub(crate) fn current_token(scope: &str, reach: &str) -> String {
    format!(
        r#"{{"token":{{"id":"{ID}","name":"Backup","scope":"{scope}","reach":{reach},"last_four":"abcd",
        "created_at":"2026-12-01T10:00:00Z","last_used_at":null,"expires_at":"2027-01-01T10:00:00Z"}},
        "workspace":{{"id":"{ID}","name":"Family","slug":"family","role":"member"}},
        "user":{{"user_id":"{ID}","display_name":"Ana"}}}}"#
    )
}

/// A page as the server writes it.
pub(crate) fn page(title: &str) -> String {
    let title = serde_json::to_string(title).unwrap();
    format!(
        r#"{{"id":"{ID}","title":{title},"kind":"page","parent_page_id":null,"space_id":"{ID}","in_space_id":"{ID}",
        "detached":false,"sort_key":"a0","other_names":[],"icon":null,"level":"full","updated_at":"2026-12-01T10:00:00Z",
        "edited_by":null,"is_public":false,"state":{{"state":"live"}},"created_by":null,
        "created_at":"2026-12-01T10:00:00Z","path":[{{"step":"space","name":"Family"}}],
        "url":"https://notes.example.org/w/family/p/1"}}"#
    )
}

/// The home of somebody who uses the program.
pub(crate) struct Home(Shell);

impl std::ops::Deref for Home {
    type Target = Shell;

    fn deref(&self) -> &Shell {
        &self.0
    }
}

impl Home {
    pub(crate) fn new() -> Self {
        let within = Path::new(env!("CARGO_TARGET_TMPDIR"));
        Self(Shell::new(env!("CARGO_BIN_EXE_ztl"), within).unwrap())
    }

    /// Somebody whose token is in a variable, with a server and a workspace.
    pub(crate) fn with_token(server: &Fake) -> Self {
        Self::new()
            .set("ZTL_SERVER", &server.address)
            .set("ZTL_TOKEN", &token())
            .set("ZTL_WORKSPACE", ID)
    }

    /// Somebody with the profile `home` for this server, and a session or a token of it.
    pub(crate) fn with_profile(server: &str) -> Self {
        let home = Self::new();
        home.write(
            "config/ztl/config.toml",
            &format!(
                "default = \"home\"\n[profiles.home]\nserver = \"{server}\"\nworkspace = \"{ID}\"\n"
            ),
        );
        home
    }

    pub(crate) fn keep_token(&self, server: &str) {
        let token = token();
        self.write_secret(
            "config/ztl/credentials.toml",
            &format!("[profiles.home]\nserver = \"{server}\"\ntoken = \"{token}\"\n"),
        );
    }

    pub(crate) fn keep_session(&self, server: &str) {
        self.write_secret(
            "run/ztl/home",
            &format!("server = \"{server}\"\nsecret = \"{SESSION}\"\n"),
        );
    }

    pub(crate) fn set(self, name: &str, value: &str) -> Self {
        Self(self.0.set(name, value))
    }

    pub(crate) fn write(&self, name: &str, content: &str) {
        fs::write(self.path(name), content).unwrap();
        self.allow(name, 0o644);
    }

    pub(crate) fn write_secret(&self, name: &str, content: &str) {
        self.0.write_secret(name, content).unwrap();
    }

    pub(crate) fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    pub(crate) fn mode(&self, name: &str) -> u32 {
        fs::metadata(self.path(name)).unwrap().permissions().mode() & 0o777
    }

    pub(crate) fn allow(&self, name: &str, mode: u32) {
        self.0.allow(name, mode).unwrap();
    }

    /// Runs `ztl` with exactly these arguments.
    pub(crate) async fn run_words(&self, words: &[&str]) -> Ran {
        self.0.run_words(words, "").await.unwrap()
    }

    /// Runs `ztl` with the words of `line` in a pipe.
    pub(crate) async fn run(&self, line: &str) -> Ran {
        self.run_with(line, "").await
    }

    pub(crate) async fn run_with(&self, line: &str, input: &str) -> Ran {
        self.0.run_with(line, input).await.unwrap()
    }

    /// Runs a line of a shell script.
    pub(crate) async fn shell(&self, line: &str) -> Ran {
        let mut shell = Command::new("sh");
        let ran = self.0.finish(shell.args(["-c", line]), "").await;
        ran.unwrap()
    }

    /// Starts `ztl` and goes on talking to it.
    pub(crate) fn talk(&self, line: &str) -> Talk {
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut child = self
            .command(&words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Talk {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()).lines(),
            beside: BufReader::new(child.stderr.take().unwrap()).lines(),
            said: String::new(),
            child,
        }
    }

    /// Runs `ztl` at a terminal.
    pub(crate) fn at_terminal(&self, line: &str) -> Terminal<'_> {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let side = || {
            let mut options = fs::OpenOptions::new();
            let file = options.read(true).write(true).open(name.to_str().unwrap());
            Stdio::from(file.unwrap())
        };
        let child = std::process::Command::new(env!("CARGO_BIN_EXE_ztl"))
            .args(line.split_whitespace())
            .env_clear()
            .envs(self.environment())
            .stdin(side())
            .stdout(side())
            .stderr(side())
            .spawn()
            .unwrap();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let screen = Arc::clone(&shown);
        let mut reading = fs::File::from(master.try_clone().unwrap());
        // It ends when the program has ended and nobody writes to the terminal any more.
        let reading = std::thread::spawn(move || {
            let mut piece = [0; 4096];
            while let Ok(count @ 1..) = reading.read(&mut piece) {
                screen.lock().unwrap().extend_from_slice(&piece[..count]);
            }
        });
        Terminal {
            child,
            keys: master,
            shown,
            reading: Some(reading),
            _home: self,
        }
    }
}

/// `ztl` with a program at both ends.
pub(crate) struct Talk {
    child: tokio::process::Child,
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
    beside: Lines<BufReader<ChildStderr>>,
    /// What it has said beside its answers so far, which [`Talk::leave`] gives back with the rest.
    said: String,
}

impl Talk {
    pub(crate) async fn say(&mut self, line: &str) {
        let line = format!("{line}\n");
        let input = self.input.as_mut().unwrap();
        input.write_all(line.as_bytes()).await.unwrap();
    }

    /// The next line. `None` at the end.
    pub(crate) async fn hear(&mut self) -> Option<String> {
        let line = tokio::time::timeout(PATIENCE, self.output.next_line());
        line.await.unwrap().unwrap()
    }

    /// The next line that it says beside its answers, on standard error. `None` at the end.
    pub(crate) async fn hear_beside(&mut self) -> Option<String> {
        let line = tokio::time::timeout(PATIENCE, self.beside.next_line());
        let line = line.await.unwrap().unwrap()?;
        self.said.push_str(&line);
        self.said.push('\n');
        Some(line)
    }

    /// Closes its standard input. Whatever it still wrote, and how it ended.
    pub(crate) async fn leave(mut self) -> Ran {
        self.input = None;
        let mut out = String::new();
        while let Some(line) = self.hear().await {
            out.push_str(&line);
            out.push('\n');
        }
        while self.hear_beside().await.is_some() {}
        let ended = tokio::time::timeout(PATIENCE, self.child.wait());
        Ran {
            code: ended.await.unwrap().unwrap().code().unwrap(),
            out,
            err: self.said,
        }
    }
}

/// `ztl` at a terminal, with somebody who reads and types.
pub(crate) struct Terminal<'a> {
    child: Child,
    keys: OwnedFd,
    shown: Arc<Mutex<Vec<u8>>>,
    /// Ends when everything that was written is in `shown`, and nobody can write any more.
    reading: Option<JoinHandle<()>>,
    /// It goes with its folder, which must not happen while the program is starting.
    _home: &'a Home,
}

impl Terminal<'_> {
    /// What is on the screen, with line breaks as they are everywhere else.
    pub(crate) fn screen(&self) -> String {
        screen(&self.shown)
    }

    /// Waits until this is on the screen.
    #[track_caller]
    pub(crate) fn wait_for(&self, text: &str) {
        wait_until(
            &format!("{text:?} is on the screen"),
            || self.screen().contains(text),
            || self.screen(),
        );
    }

    pub(crate) fn types(&self, keys: &str) {
        let mut keyboard = fs::File::from(self.keys.try_clone().unwrap());
        keyboard.write_all(keys.as_bytes()).unwrap();
    }

    /// Sends the program a signal, as `kill` does.
    pub(crate) fn gets(&self, signal: Signal) {
        let id = rustix::process::Pid::from_child(&self.child);
        rustix::process::kill_process(id, signal).unwrap();
    }

    /// Whether the terminal shows what is typed.
    pub(crate) fn has_echo(&self) -> bool {
        let modes = rustix::termios::tcgetattr(&self.keys).unwrap().local_modes;
        modes.contains(rustix::termios::LocalModes::ECHO)
    }

    /// Waits for the end of the program.
    #[track_caller]
    pub(crate) fn ends(&mut self) -> i32 {
        let mut ended = None;
        let (id, shown) = (self.child.id(), Arc::clone(&self.shown));
        let child = &mut self.child;
        wait_until(
            "the program has ended",
            || {
                ended = child.try_wait().unwrap();
                ended.is_some()
            },
            || state(id, &shown),
        );
        // The last words may still be on their way to the screen.
        if let Some(reading) = self.reading.take() {
            reading.join().unwrap();
        }
        ended.unwrap().code().unwrap()
    }
}

/// What is on a screen, with line breaks as they are everywhere else.
fn screen(shown: &Mutex<Vec<u8>>) -> String {
    let shown = shown.lock().unwrap();
    String::from_utf8_lossy(&shown).replace("\r\n", "\n")
}

/// What a program is doing, for whoever reads why it did not end: what is on the screen, whether it runs,
/// waits or waits for the disk, and for how long it had a processor.
fn state(id: u32, shown: &Mutex<Vec<u8>>) -> String {
    let status = fs::read_to_string(format!("/proc/{id}/stat"));
    format!("{:?}, {status:?}", screen(shown))
}

impl Drop for Terminal<'_> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
