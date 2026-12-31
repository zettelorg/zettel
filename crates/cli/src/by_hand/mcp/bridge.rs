//! Passes messages on: each line of a client is one POST, and its answer is one line, whenever it comes.

use std::collections::HashMap;
use std::io;

use reqwest::header::ACCEPT;
use reqwest::{Method, RequestBuilder, Url};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};

use super::message::{Kind, Message, Passed, no_answer};
use super::others;
use crate::aftermath::Aftermath;
use crate::client::{
    Client, ClientError, Earlier, End, Errand, Last, Refusing, Repeat, Reply, Waits, deliver,
    judged, named, patiently,
};
use crate::output::note;
use crate::problem::Problem;
use crate::report;
use crate::text::Clean;

/// Requests that wait for an answer at the same time. The server takes fewer.
const MAX_OPEN: usize = 64;

const NO_MCP: &str = "ztl: this server does not offer MCP: it is too old, or its ZETTEL_MCP is off, \
    or its ZETTEL_AI";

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
    end: End<Reply>,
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
        let repeat = match passed.kind {
            Kind::Call => Repeat::of_tool(),
            Kind::First | Kind::Other => Repeat::Reads,
        };
        let request = named(request, repeat);
        let address = self.client.address_of_server();
        let id = passed.id.clone();
        let work = self.working.spawn(async move {
            let errand = Errand {
                repeat,
                waits: Waits::AiClient,
                address: &address,
            };
            let end = send(&request, errand).await;
            Answered { passed, end }
        });
        if let Some(id) = id {
            self.open.insert(id, work);
        }
        None
    }

    /// The line for an answer that has come. `None` if nobody waits for one.
    fn answer(&mut self, done: Result<(Id, Answered), JoinError>) -> Option<String> {
        // Only a request that was cancelled ends without an answer.
        let (work, Answered { passed, end }) = done.ok()?;
        let End { last, earlier } = end;
        let reply = match last {
            Last::Answered(reply) | Last::Refused(reply) => Ok(reply),
            Last::Failed(error) => Err(error),
        };
        let Some(id) = passed.id.clone() else {
            // Nobody waits for the answer to a notification.
            if let Err(why) = reply.and_then(|reply| self.taken(&reply)) {
                note(&format!(
                    "ztl: the server did not take a notification: {why}"
                ));
            }
            return None;
        };
        let answer = reply.and_then(|reply| self.read(&passed, &id, &reply));
        let answer = match (answer, earlier) {
            (Ok(answer), Earlier::Nothing) => Ok(answer),
            (Ok(answer), Earlier::Perhaps) => Ok(others::told(answer)),
            (Err(error), _) => Err(error.after(earlier, Refusing::JustRefuses)),
        };
        // It may have been cancelled just after it came, or a second request has the same id.
        if self.open.get(&id).is_none_or(|open| open.id() != work) {
            return None;
        }
        self.open.remove(&id);
        let after = match passed.kind {
            Kind::Call => Aftermath::Changed { check: None },
            Kind::First | Kind::Other => Aftermath::Harmless,
        };
        Some(match answer {
            Ok(answer) => answer,
            Err(ClientError::TooOld { .. }) => no_answer(&id, NO_MCP),
            Err(error) => no_answer(&id, &report::line(&after.unanswered(error), None)),
        })
    }

    fn taken(&self, reply: &Reply) -> Result<(), ClientError> {
        if reply.status.is_success() {
            return Ok(());
        }
        Err(self.client.refused(reply))
    }

    /// The JSON-RPC message in an answer, whatever its status: an error of the protocol has one too.
    fn read(&mut self, passed: &Passed, id: &str, reply: &Reply) -> Result<String, ClientError> {
        let message: Option<Value> = serde_json::from_slice(&reply.body).ok();
        let message = message.filter(|message| message["jsonrpc"] == "2.0");
        let message = message.ok_or_else(|| self.client.refused(reply))?;
        let is_answer = message.get("result").or(message.get("error")).is_some();
        let answers = message.get("id").map(Value::to_string);
        if !is_answer || answers.as_deref() != Some(id) {
            return Ok(not_for(id, &message));
        }
        if passed.kind == Kind::First
            && let Some(version) = message["result"]["protocolVersion"].as_str()
        {
            self.agreed = Some(version.to_owned());
        }
        self.client.json(reply)
    }
}

/// Sends a message, again if that can help: when the connection broke, or when the server could not even let it in.
/// What a tool says about its own trouble is an answer like any other, and passed on. The server has tried again by
/// then, and nobody does that work twice.
async fn send(request: &RequestBuilder, errand: Errand<'_>) -> End<Reply> {
    let address = errand.address;
    let once = || {
        let again = request.try_clone().ok_or_else(|| {
            ClientError::NoClient("a message of this kind cannot be sent twice".to_owned())
        });
        async move { Ok(judged(deliver(again?, address).await?)) }
    };
    patiently(errand, once).await
}

/// The answer to a request when the server's names another or none. The client would wait for ever for its
/// own. An error without an id is about this request: the server could not read who asked.
fn not_for(id: &str, message: &Value) -> String {
    let said = message["error"]["message"].as_str();
    let said = said
        .filter(|_| message["id"].is_null())
        .unwrap_or("nothing about this request");
    no_answer(
        id,
        &format!(
            "ztl: the server answered: {}",
            Clean::line(said).cut(1000).as_str()
        ),
    )
}

async fn write(output: &mut (impl AsyncWrite + Unpin), answer: &str) -> io::Result<()> {
    let line = format!("{}\n", Clean::json(answer).as_str());
    output.write_all(line.as_bytes()).await?;
    output.flush().await
}
