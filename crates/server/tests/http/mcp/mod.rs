//! The endpoint for AI clients, on the real server. How it speaks the protocol is tested in `zettel-mcp`,
//! and every tool with every wrong token in `sweep/tools.rs`.

mod activity;
mod carry;
mod endpoint;
mod found;
mod lines;
mod once;
mod readers;
mod tag_lines;
mod text_lines;

use anyhow::{Context as _, Result, ensure};
use axum::http::{HeaderName, Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{ChangeKey, TokenScope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture};

use crate::support::{Answer, App, Call};

const VERSION: &str = "2026-07-28";

/// The tools that find and run others. They are no routes.
const OF_THE_ENDPOINT: [&str; 3] = ["find_tools", "run_read_tool", "run_tool"];

/// What `Assistant::tools` says of a tool that is in no list, not even in the one of `?tools=all`.
const IN_NO_LIST: &str = "inNoList";

/// The tool that runs `definition`, which is how a client reaches a tool that no list has. A tool of a list is
/// called under its own name.
pub(crate) fn runner_of(definition: &Value) -> Option<&'static str> {
    let is_found = definition[IN_NO_LIST] == true;
    let reads = definition["annotations"]["readOnlyHint"] == true;
    is_found.then_some(if reads { "run_read_tool" } else { "run_tool" })
}

/// An AI client with a token.
#[derive(Debug, Clone)]
pub(crate) struct Assistant {
    app: App,
    token: String,
    /// Of the address, with their `?`.
    options: &'static str,
    /// The `Change-Key` of each message, as `ztl mcp` sends one.
    key: Option<ChangeKey>,
}

/// What a tool answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Told {
    Done(Value),
    /// The body of the error.
    Refused(Value),
}

impl Told {
    /// The code of the error, or `done`.
    pub(crate) fn code(&self) -> &str {
        match self {
            Self::Done(_) => "done",
            Self::Refused(error) => error["code"].as_str().unwrap_or("none"),
        }
    }

    pub(crate) fn done(self) -> Result<Value> {
        match self {
            Self::Done(value) => Ok(value),
            Self::Refused(error) => anyhow::bail!("refused: {error}"),
        }
    }
}

impl Assistant {
    pub(crate) fn new(app: &App, token: impl Into<String>) -> Self {
        Self {
            app: app.clone(),
            token: token.into(),
            options: "",
            key: None,
        }
    }

    /// The same, connected to an address with other options.
    pub(crate) fn with_options(self, options: &'static str) -> Self {
        Self { options, ..self }
    }

    pub(crate) fn with_key(self, key: ChangeKey) -> Self {
        let key = Some(key);
        Self { key, ..self }
    }

    pub(crate) async fn call(&self, tool: &str, arguments: Value) -> Result<Told> {
        let call = json!({ "name": tool, "arguments": arguments });
        let mut result = self.ask("tools/call", call).await?;
        let answer = result["structuredContent"].take();
        Ok(if result["isError"] == true {
            Told::Refused(answer)
        } else {
            Told::Done(answer)
        })
    }

    /// The same as a model does it that has read nothing before: with the line that the first answer says is
    /// right.
    pub(crate) async fn insist(&self, tool: &str, arguments: Value) -> Result<Told> {
        self.insist_through(None, tool, arguments).await
    }

    /// The same for a tool as a client reaches it: under its own name, or through the tool that runs it.
    pub(crate) async fn insist_through(
        &self,
        runner: Option<&str>,
        tool: &str,
        mut arguments: Value,
    ) -> Result<Told> {
        let call = async |arguments: Value| match runner {
            None => self.call(tool, arguments).await,
            Some(runner) => {
                let outer = json!({ "name": tool, "arguments": arguments });
                self.call(runner, outer).await
            }
        };
        let first = call(arguments.clone()).await?;
        match &first {
            Told::Refused(error) if first.code() == "destination_changed" => {
                let argument = error["field"].as_str().context("no field")?;
                arguments[argument] = error[argument].clone();
                call(arguments).await
            }
            Told::Done(_) | Told::Refused(_) => Ok(first),
        }
    }

    /// The definitions of all tools that this token is offered. The list has many of them in short, and some are in
    /// no list, so this asks for them and for their arguments as a model does.
    pub(crate) async fn tools(&self) -> Result<Vec<Value>> {
        let all = self.clone().with_options("?tools=all");
        let answer = all.send(message("tools/list", json!({}))).await?;
        let mut result: Value = answer.json()?;
        let tools = result["result"]["tools"].as_array_mut();
        let mut tools = std::mem::take(tools.context("no list")?);
        // Those of the endpoint itself are no routes.
        tools.retain(|tool| !OF_THE_ENDPOINT.iter().any(|name| tool["name"] == *name));
        // Whoever finds nothing is told the names of all that the token may use.
        let Told::Done(told) = self.call("find_tools", json!({ "query": "" })).await? else {
            anyhow::bail!("nothing was told");
        };
        let named = told["names"].as_object().context("no names")?;
        let named = named.values().filter_map(Value::as_array).flatten();
        let unlisted: Vec<Value> = named
            .filter(|name| !tools.iter().any(|tool| tool["name"] == **name))
            .map(|name| json!({ "name": name, IN_NO_LIST: true }))
            .collect();
        tools.extend(unlisted);
        for some in tools.chunks_mut(5) {
            let names: Vec<_> = some.iter().filter_map(|it| it["name"].as_str()).collect();
            let query = json!({ "query": names.join(" ") });
            let told = self.call("find_tools", query).await?;
            let Told::Done(told) = told else {
                anyhow::bail!("{told:?}");
            };
            let told = told["tools"].as_array().context("nothing found")?;
            ensure!(told.len() == some.len(), "not all were found: {told:?}");
            for (tool, known) in some.iter_mut().zip(told) {
                ensure!(tool["name"] == known["name"], "{tool} is not {known}");
                tool["inputSchema"] = known["input_schema"].clone();
                // One that no list has: the hint is made of this.
                if tool["annotations"].is_null() {
                    tool["annotations"] = json!({ "readOnlyHint": known["effect"] == "read" });
                }
            }
        }
        Ok(tools)
    }

    async fn ask(&self, method: &str, params: Value) -> Result<Value> {
        let answer = self.send(message(method, params)).await?;
        ensure!(answer.status == StatusCode::OK, "{answer:?}");
        let mut body: Value = answer.json()?;
        ensure!(body["error"].is_null(), "{body}");
        Ok(body["result"].take())
    }

    async fn send(&self, message: Value) -> Result<Answer> {
        let call = post(&self.app, self.options, &message);
        let bearer = format!("Bearer {}", self.token);
        let call = call.header(header::AUTHORIZATION, bearer);
        let call = match self.key {
            Some(key) => call.key(key),
            None => call,
        };
        call.send().await
    }
}

/// A message as every client writes it since 2026-07-28.
fn message(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": VERSION,
        "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
}

/// A request with `message` and no credential. It says nothing about where it comes from, as programs do.
fn post(app: &App, options: &str, message: &Value) -> Call {
    let named = |name: &'static str| HeaderName::from_static(name);
    let mut call = app
        .call_from_anywhere(Method::POST, &format!("/api/mcp{options}"))
        .header(header::HOST, "notes.example.org")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header(named("mcp-protocol-version"), VERSION);
    if let Some(method) = message["method"].as_str() {
        call = call.header(named("mcp-method"), method);
    }
    if let Some(name) = message["params"]["name"].as_str() {
        call = call.header(named("mcp-name"), name);
    }
    call.json(message.to_string())
}

/// A token for the whole workspace, whose owner lets AI clients write everywhere with it. One that only
/// reads cannot have that consent, and does not need it.
pub(crate) async fn trusted(
    db: &TestDb,
    workspace: &Fixture,
    owner: &Actor,
    scope: TokenScope,
) -> Result<String> {
    let secret = workspace.api_token(db, owner, scope).await?;
    if scope == TokenScope::Read {
        return Ok(secret);
    }
    let agree = "UPDATE api_tokens SET mcp_writes_everywhere = TRUE
                  WHERE token_sha256 = sha256($1::text::bytea)";
    ensure!(db.run(agree, &[&secret]).await? == 1, "no such token");
    Ok(secret)
}
