//! The protocol. `rmcp` speaks it, and nothing outside this crate knows that.

use std::borrow::Cow;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use axum::Router;
use axum::http::request::Parts;
use axum::middleware::from_fn;
use axum::routing::{MethodRouter, post_service};
use futures_util::FutureExt as _;
use rmcp::handler::server::ServerHandler;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, DiscoverResult, ErrorData,
    Implementation, InitializeRequestParams, InitializeResult, JsonObject, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use zettel_ops::Catalog;
use zettel_tools::{
    Api, Caller, Failure, MOST_CHARS_OF_A_FILE, NotATool, Reply, Tool, ToolProblem, Tools, capped,
};

use crate::definition::listed;
use crate::envelope::{Envelope, fill};
use crate::finder::Finder;
use crate::icon::icons;
use crate::instructions::instructions;
use crate::options::Options;

/// The largest request, in bytes. A request with the text of a page will need more.
const BODY_LIMIT: usize = 1024 * 1024;

/// The largest file that a tool takes fits, with everything that is around it.
const _: () = assert!(MOST_CHARS_OF_A_FILE + 64 * 1024 < BODY_LIMIT);

/// How long a client may keep the list of tools and what the server says about itself: they are the same
/// for a token as long as the server runs.
const FRESH_FOR_MS: u64 = 5 * 60 * 1000;

/// What this server speaks. The first three begin with `initialize`, and get no session.
const VERSIONS: &[ProtocolVersion] = &[
    ProtocolVersion::V_2025_03_26,
    ProtocolVersion::V_2025_06_18,
    ProtocolVersion::V_2025_11_25,
    ProtocolVersion::V_2026_07_28,
];

/// The endpoint: a tool for every route in `catalog` that takes an API token, and each call goes through
/// `api`, which has to be the whole application with everything around it.
///
/// Every request needs a [`Caller`] and [`Options`] in its extensions. What does not have them is answered
/// with an error, so nobody is let in by forgetting them.
///
/// # Errors
///
/// If a route cannot be made into a tool.
pub fn service(api: Router, catalog: &Catalog, version: &str) -> Result<MethodRouter, NotATool> {
    let zettel = Zettel {
        api,
        tools: Arc::new(Tools::read(catalog)?),
        version: version.into(),
    };
    // Whoever builds this checks `Origin` before anybody gets here, and more strictly: `rmcp` takes an
    // origin without a port for one with any port. It reads `Host` as well, but behind a proxy that can be
    // anything, and with a token in every request nothing depends on it.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts()
        .disable_allowed_origins()
        .with_max_request_body_bytes(BODY_LIMIT);
    let sessions = Arc::new(NeverSessionManager::default());
    let service = StreamableHttpService::new(move || Ok(zettel.clone()), sessions, config);
    Ok(post_service(service).layer(from_fn(fill)))
}

#[derive(Debug, Clone)]
struct Zettel {
    api: Router,
    tools: Arc<Tools>,
    version: Arc<str>,
}

/// What the server found out about a request before it came here.
struct Admitted<'a> {
    caller: &'a Caller,
    options: Options,
    outer: &'a Parts,
    envelope: &'a Envelope,
}

impl<'a> Admitted<'a> {
    fn of(context: &'a RequestContext<RoleServer>) -> Result<Self, ErrorData> {
        let parts = context.extensions.get::<Parts>();
        let admitted = parts.and_then(|outer| {
            Some(Self {
                caller: outer.extensions.get()?,
                options: *outer.extensions.get()?,
                outer,
                envelope: outer.extensions.get()?,
            })
        });
        admitted.ok_or_else(|| {
            tracing::error!("an MCP request arrived without its caller");
            ErrorData::internal_error("internal server error", None)
        })
    }
}

/// What a name in `tools/call` stands for.
enum Named<'a> {
    Tool(&'a Tool),
    Finder(Finder),
}

impl Zettel {
    fn named(&self, name: &str) -> Option<Named<'_>> {
        let finder = Finder::named(name).map(Named::Finder);
        finder.or_else(|| self.tools.find(name).map(Named::Tool))
    }

    async fn answer(
        &self,
        named: Named<'_>,
        arguments: JsonObject,
        api: &Api<'_>,
        options: Options,
    ) -> Result<Reply, Failure> {
        match named {
            Named::Finder(finder) => {
                let tools = (&*self.tools, options.tools);
                finder.run(arguments, tools, api).await
            }
            // The route would refuse it as well, but only if other people really could read the page then.
            // So it is told that this call is in vain: it refuses, and writes down that it was tried, which
            // is what the owner of the token most wants to know.
            Named::Tool(tool) if tool.agrees_to_new_readers() && !tool.is_for(api.caller) => {
                tool.try_in_vain(arguments, api).await;
                let message = "this takes a token that may share, for the whole workspace";
                Err(Failure::new(ToolProblem::NotWithThisToken, message))
            }
            // Whether it is in the list of this caller does not matter: the route decides.
            Named::Tool(tool) => tool.run(arguments, api).await,
        }
    }
}

impl ServerHandler for Zettel {
    fn get_info(&self) -> ServerConfig {
        let about = Implementation::new("zettel", &*self.version)
            .with_title("Zettel")
            .with_icons(icons());
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(about)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(VERSIONS)
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let text = instructions(&self.tools, Admitted::of(&context)?.caller);
        let result = self.negotiate_initialize(&request)?;
        context.peer.set_peer_info(request);
        Ok(result.with_instructions(text))
    }

    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        let text = instructions(&self.tools, Admitted::of(&context)?.caller);
        let info = self.get_info().with_instructions(text);
        let mut result = DiscoverResult::from_server_info(VERSIONS.to_vec(), info);
        result.ttl_ms = FRESH_FOR_MS;
        result.cache_scope = CacheScope::Private;
        Ok(result)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let Admitted {
            caller, options, ..
        } = Admitted::of(&context)?;
        let listed = ListToolsResult::with_all_items(listed(&self.tools, caller, options));
        Ok(listed
            .with_ttl_ms(FRESH_FOR_MS)
            .with_cache_scope(CacheScope::Private))
    }

    /// `rmcp` runs this in a task of its own. So nobody notices by itself that the client has left, and
    /// nobody would answer after a panic: both are seen to here.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Admitted {
            caller,
            options,
            outer,
            envelope,
        } = Admitted::of(&context)?;
        let Some(named) = self.named(&request.name) else {
            let name = capped(&request.name);
            tracing::info!(?name, "an AI client called a tool that does not exist");
            let message = format!("there is no tool {name:?}");
            return Err(ErrorData::invalid_params(message, None));
        };
        let work = async {
            let api = Api {
                router: &self.api,
                caller,
                outer,
            };
            let arguments = request.arguments.unwrap_or_default();
            self.answer(named, arguments, &api, options).await
        };
        let done = tokio::select! {
            biased;
            // Nobody reads this answer. What the work has not committed yet is undone with it.
            () = context.ct.cancelled() => return Err(ErrorData::internal_error("cancelled", None)),
            done = AssertUnwindSafe(work).catch_unwind() => done,
        };
        let result = done.unwrap_or_else(|_panic| {
            tracing::error!(tool = %request.name, "a tool panicked");
            Err(Failure::internal())
        });
        let code = result.as_ref().err().map_or("done", Failure::code);
        tracing::info!(tool = %request.name, code, "an AI client called a tool");
        Ok(answered(result, envelope))
    }
}

/// The answer goes into the envelope, and `rmcp` gets what stands for it.
fn answered(result: Result<Reply, Failure>, envelope: &Envelope) -> CallToolResponse {
    let result = match result {
        Ok(reply) => CallToolResult::structured(envelope.keep(reply)),
        Err(failure) => CallToolResult::structured_error(envelope.keep(failure.into())),
    };
    result.into()
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "memory_tests.rs"]
mod memory_tests;
