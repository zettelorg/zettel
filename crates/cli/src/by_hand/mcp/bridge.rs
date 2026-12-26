//! Passes messages on: each line of a client is one POST, and its answer is one line, whenever it comes.

use std::collections::HashMap;
use std::io;

use reqwest::header::ACCEPT;
use reqwest::{Method, Url};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};

use super::message::{Message, Passed, no_answer};
use crate::client::{Client, ClientError, Reply, deliver};
use crate::output::note;
use crate::problem::Problem;
use crate::report;
use crate::text::Clean;

/// Requests that wait for an answer at the same time. The server takes fewer.
const MAX_OPEN: usize = 64;

const NO_MCP: &str = "ztl: this server does not offer MCP: it is too old, or its ZETTEL_MCP is off";

pub(super) struct Bridge<'a> {
    client: &'a Client<'a>,
    url: Url,
    /// The version of the protocol that the first answer named.
    agreed: Option<String>,
    working: JoinSet<Answered>,
    /// What waits for an answer, by the id that the client gave it.
    open: HashMap<String, AbortHandle>,
}

struct Answered {
    passed: Passed,
    reply: Result<Reply, ClientError>,
}

/// What happens next.
enum Event {
    Line,
    Answer(Result<(Id, Answered), JoinError>),
    /// The client has gone, and everything it asked is answered.
    End,
}

impl<'a> Bridge<'a> {
    pub(super) fn new(client: &'a Client<'a>, url: Url) -> Self {
        Self {
            client,
            url,
            agreed: None,
            working: JoinSet::new(),
            open: HashMap::new(),
        }
    }

    /// Works until the client closes `input` and has all its answers.
    pub(super) async fn run(
        mut self,
        mut input: impl AsyncBufRead + Unpin,
        mut output: impl AsyncWrite + Unpin,
    ) -> Result<(), Problem> {
        let mut line = Vec::new();
        let mut is_open = true;
        loop {
            // What was read of a line before an answer came stays in `line`.
            let event = tokio::select! {
                read = input.read_until(b'\n', &mut line), if is_open => {
                    read.map(|_| Event::Line).map_err(Problem::here("cannot read the next message"))
                }
                Some(done) = self.working.join_next_with_id() => Ok(Event::Answer(done)),
                else => Ok(Event::End),
            }?;
            let answer = match event {
                Event::Line if line.is_empty() => {
                    is_open = false;
                    None
                }
                Event::Line => self.take(&std::mem::take(&mut line)),
                Event::Answer(done) => self.answer(done),
                Event::End => return Ok(()),
            };
            if let Some(answer) = answer {
                let written = write(&mut output, &answer).await;
                written.map_err(Problem::here("cannot write an answer"))?;
            }
        }
    }

    /// Passes a message on. What it returns is an answer that needs no server.
    fn take(&mut self, line: &[u8]) -> Option<String> {
        let line = line.trim_ascii();
        if line.is_empty() {
            return None;
        }
        match Message::read(line, self.agreed.as_deref()) {
            Message::Pass(passed) => self.pass(passed, line),
            Message::Cancel(id) => {
                // Dropping the connection is how the server learns of it.
                if let Some(work) = self.open.remove(&id) {
                    work.abort();
                }
                None
            }
            Message::Nothing => None,
            Message::Wrong(answer) => Some(answer),
        }
    }

    fn pass(&mut self, passed: Passed, line: &[u8]) -> Option<String> {
        if self.working.len() >= MAX_OPEN {
            let id = passed.id?;
            return Some(no_answer(
                &id,
                "too many requests are waiting for an answer",
            ));
        }
        let mut request = self
            .client
            .request(Method::POST, self.url.clone())
            .header(ACCEPT, "application/json, text/event-stream")
            .header("content-type", "application/json")
            .body(line.to_vec());
        for (name, value) in &passed.headers {
            request = request.header(*name, value);
        }
        let address = self.client.address_of_server();
        let id = passed.id.clone();
        let work = self.working.spawn(async move {
            let reply = deliver(request, &address).await;
            Answered {
                passed,
                reply: reply.map_err(ClientError::from),
            }
        });
        if let Some(id) = id {
            self.open.insert(id, work);
        }
        None
    }

    /// The line for an answer that has come. `None` if nobody waits for one.
    fn answer(&mut self, done: Result<(Id, Answered), JoinError>) -> Option<String> {
        // Only a request that was cancelled ends without an answer.
        let (work, Answered { passed, reply }) = done.ok()?;
        let answer = reply.and_then(|reply| self.read(&passed, &reply));
        let Some(id) = passed.id else {
            if let Err(error) = answer {
                note(&format!(
                    "ztl: the server did not take a notification: {error}"
                ));
            }
            return None;
        };
        // It may have been cancelled just after it came, or a second request has the same id.
        if self.open.get(&id).is_none_or(|open| open.id() != work) {
            return None;
        }
        self.open.remove(&id);
        Some(match answer {
            Ok(answer) => answer,
            Err(ClientError::TooOld { .. }) => no_answer(&id, NO_MCP),
            Err(error) => no_answer(&id, &report::line(&error.into(), None)),
        })
    }

    /// The JSON-RPC message in an answer, whatever its status: an error of the protocol has one too.
    fn read(&mut self, passed: &Passed, reply: &Reply) -> Result<String, ClientError> {
        let message: Option<Value> = serde_json::from_slice(&reply.body).ok();
        let message = message.filter(|message| message["jsonrpc"] == "2.0");
        let Some(message) = message else {
            // Nothing is the right answer to a notification.
            if passed.id.is_none() && reply.status.is_success() {
                return Ok(String::new());
            }
            return Err(self.client.refused(reply));
        };
        if passed.is_first
            && let Some(version) = message["result"]["protocolVersion"].as_str()
        {
            self.agreed = Some(version.to_owned());
        }
        self.client.json(reply)
    }
}

async fn write(output: &mut (impl AsyncWrite + Unpin), answer: &str) -> io::Result<()> {
    let line = format!("{}\n", Clean::json(answer).as_str());
    output.write_all(line.as_bytes()).await?;
    output.flush().await
}
