//! An AI assistant, with the client that the makers of the protocol give to everybody.

use std::process::Stdio;

use anyhow::{Context as _, Result};
use rmcp::RoleClient;
use rmcp::model::{CallToolRequestParams, ProtocolVersion};
use rmcp::service::{ClientLifecycleMode, RunningService, serve_client_with_lifecycle};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use serde_json::Value;
use tokio::process::Child;
use zettel_test_support::shell::Shell;

/// Which of its two beginnings of a conversation a client knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaks {
    /// Every request says all there is to say.
    Newest,
    /// The two agree on a version first.
    Older,
}

impl Speaks {
    fn lifecycle(self) -> ClientLifecycleMode {
        match self {
            Self::Newest => ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::LATEST],
            },
            Self::Older => ClientLifecycleMode::Initialize,
        }
    }
}

/// What came back from a tool.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    Done(Value),
    /// It says that it did not do it, and why.
    Refused(Value),
    /// There was no answer of the tool, but this.
    Nothing(String),
}

impl Told {
    /// The code of the refusal, or how else it went.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Done(_) => "done",
            Self::Refused(why) => why["code"].as_str().unwrap_or("no code"),
            Self::Nothing(_) => "nothing",
        }
    }

    /// The line that a person would have to approve, if that is what is missing. With the name of the
    /// argument that it goes in.
    #[must_use]
    pub fn line(&self) -> Option<(&str, &str)> {
        match self {
            Self::Refused(why)
                if ["destination_needed", "destination_changed"].contains(&self.code()) =>
            {
                let argument = why["field"].as_str()?;
                Some((argument, why[argument].as_str()?))
            }
            Self::Done(_) | Self::Refused(_) | Self::Nothing(_) => None,
        }
    }
}

/// A client with a token, connected to the server.
#[derive(Debug)]
pub struct Assistant {
    client: RunningService<RoleClient, ()>,
    /// `ztl mcp`, if that is in between. It is killed when this is dropped.
    _bridge: Option<Child>,
}

impl Assistant {
    /// Connects to the server at this address.
    ///
    /// # Errors
    ///
    /// Fails if the server does not want it.
    pub async fn connect(server: &str, secret: &str, speaks: Speaks) -> Result<Self> {
        zettel_tls::use_ring();
        let config = StreamableHttpClientTransportConfig::with_uri(format!("{server}/api/mcp"))
            .auth_header(secret);
        let transport = StreamableHttpClientTransport::with_client(reqwest::Client::new(), config);
        let client = serve_client_with_lifecycle((), transport, speaks.lifecycle());
        Ok(Self {
            client: client.await?,
            _bridge: None,
        })
    }

    /// Starts `ztl mcp` at this shell, as a program does that can only start another one. The shell knows the
    /// server and the token.
    ///
    /// # Errors
    ///
    /// Fails if the server does not want it.
    pub async fn through_ztl(shell: &Shell, speaks: Speaks) -> Result<Self> {
        Self::bridged(shell, &["mcp"], speaks).await
    }

    /// The same with one of several profiles of the shell, as each program has its own.
    ///
    /// # Errors
    ///
    /// Fails if the server does not want it.
    pub async fn through_ztl_as(shell: &Shell, profile: &str, speaks: Speaks) -> Result<Self> {
        Self::bridged(shell, &["mcp", "--profile", profile], speaks).await
    }

    async fn bridged(shell: &Shell, words: &[&str], speaks: Speaks) -> Result<Self> {
        let mut bridge = shell.command(words);
        let mut bridge = bridge
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let output = bridge.stdout.take().context("no standard output")?;
        let input = bridge.stdin.take().context("no standard input")?;
        let client = serve_client_with_lifecycle((), (output, input), speaks.lifecycle());
        Ok(Self {
            client: client.await?,
            _bridge: Some(bridge),
        })
    }

    /// The names of the tools in its list.
    ///
    /// # Errors
    ///
    /// Fails if there is no answer.
    pub async fn tools(&self) -> Result<Vec<String>> {
        let tools = self.client.list_all_tools().await?.into_iter();
        Ok(tools.map(|tool| tool.name.into_owned()).collect())
    }

    /// Calls a tool.
    ///
    /// # Errors
    ///
    /// Fails if `arguments` is no object, or an answer is not of the kind that this server gives.
    pub async fn call(&self, tool: &'static str, arguments: Value) -> Result<Told> {
        let Value::Object(arguments) = arguments else {
            anyhow::bail!("{tool} needs an object");
        };
        let call = CallToolRequestParams::new(tool).with_arguments(arguments);
        let answer = match self.client.call_tool(call).await {
            Ok(answer) => answer,
            Err(problem) => {
                return Ok(Told::Nothing(format!("{:#}", anyhow::Error::from(problem))));
            }
        };
        let content = answer.structured_content.context("only text")?;
        Ok(if answer.is_error == Some(true) {
            Told::Refused(content)
        } else {
            Told::Done(content)
        })
    }

    /// Calls a tool, and does it with the line that the first answer asks for: somebody says yes to it.
    ///
    /// # Errors
    ///
    /// Fails as [`Assistant::call`] does.
    pub async fn call_with_a_yes(&self, tool: &'static str, mut arguments: Value) -> Result<Told> {
        let told = self.call(tool, arguments.clone()).await?;
        let Some((argument, line)) = told.line() else {
            return Ok(told);
        };
        arguments[argument] = line.into();
        self.call(tool, arguments).await
    }
}
