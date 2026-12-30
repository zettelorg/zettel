//! An address without its workspace, for a program: `/api/pages/…` is `/api/workspaces/{its workspace}/pages/…` to whoever
//! shows an API token, because a token is for one workspace.
//!
//! It is written out in full here, around the whole application and before any route is looked for. So nothing else has to
//! know of it: the routes, who may do what, the limits, the name of a change and the log have the full address, and a
//! request that is sent again in the other form is the same one.
//!
//! The first word after `/api/` says whether an address is a short one, and no route outside of a workspace begins with such
//! a word: a test holds that.

use std::collections::BTreeSet;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::anyhow;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, Uri};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use tower::Layer as _;
use zettel_api::WorkspaceId;
use zettel_db::{DbError, Refusal};

use super::Client;
use super::callers::workspace_of;
use super::once::{Unsaid, made_before};
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::NotAnswered;
use crate::openapi::catalog;

/// What the address of every route in a workspace begins with.
const IN_A_WORKSPACE: &str = "/api/workspaces/{workspace_id}/";

/// The first words of what there is in a workspace: `pages`, `search`.
static AREAS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    // Without the document no route is served either.
    let operations = catalog().map_or(&[][..], |catalog| catalog.operations());
    let paths = operations.iter().map(|it| it.path.as_str());
    let inside = paths.filter_map(|path| path.strip_prefix(IN_A_WORKSPACE));
    inside.filter_map(|rest| rest.split('/').next()).collect()
});

/// Why nobody can say which workspace a short address is about. It goes with the request to where an address without a
/// route is answered: its answer has the headers and the line in the log that every other has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoWorkspace {
    /// A person at a browser can be in several.
    NotNamed,
    /// Nobody is known by what they show, if they show anything.
    Stranger,
    /// The same, and the change that they ask for was made before, maybe while their token was still good.
    MadeBefore,
    /// The same, and nobody knows yet whether that change is stored.
    MaybeMade,
    /// The database did not say who it is.
    NotAnswered,
    TooManyAsk {
        wait: Duration,
    },
}

impl From<NoWorkspace> for AppError {
    fn from(why: NoWorkspace) -> Self {
        match why {
            NoWorkspace::NotNamed => {
                let message = "say which workspace: begin the address with `/api/workspaces/{workspace_id}/`. Only an \
                               API token can leave that out, because it is for one";
                Self::bad_request("workspace_id", message)
            }
            NoWorkspace::Stranger => Refusal::SIGN_IN_FIRST.into(),
            NoWorkspace::MadeBefore => Refusal::DONE_ALREADY.into(),
            NoWorkspace::MaybeMade => {
                DbError::OutcomeUnknown(anyhow!("it was refused the second time")).into()
            }
            NoWorkspace::NotAnswered => {
                DbError::Unavailable(anyhow!("nobody could say which workspace this is about"))
                    .into()
            }
            NoWorkspace::TooManyAsk { wait } => Self::RateLimited { wait },
        }
    }
}

/// `app`, which has to be complete, for whoever leaves the workspace out as well.
pub(crate) fn around(app: Router, state: AppState) -> Router {
    Router::new().fallback_service(from_fn_with_state(state, write_out).layer(app))
}

async fn write_out(
    State(state): State<AppState>,
    client: Client,
    mut request: Request,
    next: Next,
) -> Response {
    if is_short(request.uri().path()) {
        match workspace_of(&state, &client, request.headers()).await {
            Ok(workspace) => {
                if let Some(whole) = in_full(request.uri(), workspace) {
                    *request.uri_mut() = whole;
                }
            }
            Err(why) => {
                let asked = (request.method(), request.headers());
                let why = unless_made(why, asked, &state).await;
                if why == NoWorkspace::NotAnswered {
                    request.extensions_mut().insert(NotAnswered);
                }
                request.extensions_mut().insert(why);
            }
        }
    }
    next.run(request).await
}

/// Whoever sends a change again takes a refusal for the news that it was never made. So somebody whose token is gone since
/// hears that it was made, as they do at the whole address (`once.rs`).
async fn unless_made(
    why: NoWorkspace,
    (method, headers): (&Method, &HeaderMap),
    state: &AppState,
) -> NoWorkspace {
    if why != NoWorkspace::Stranger {
        return why;
    }
    match made_before(method, headers, state).await {
        Ok(false) => why,
        Ok(true) => NoWorkspace::MadeBefore,
        Err(Unsaid::NotOver) => NoWorkspace::MaybeMade,
        Err(Unsaid::NotAnswered) => NoWorkspace::NotAnswered,
    }
}

fn is_short(path: &str) -> bool {
    let first = path
        .strip_prefix("/api/")
        .and_then(|rest| rest.split('/').next());
    first.is_some_and(|first| AREAS.contains(first))
}

/// `None` for an address that would be too long.
fn in_full(short: &Uri, workspace: WorkspaceId) -> Option<Uri> {
    let rest = short.path_and_query()?.as_str().strip_prefix("/api")?;
    let whole = format!("/api/workspaces/{}{rest}", workspace.0);
    let mut parts = short.clone().into_parts();
    parts.path_and_query = Some(whole.parse().ok()?);
    Uri::from_parts(parts).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is served beside the document. A new route there gets its word here, or an address could mean two things.
    const UNDOCUMENTED: [&str; 4] = ["docs", "mcp", "openapi.json", "scim"];

    #[test]
    fn no_short_address_is_that_of_another_route() {
        let paths = catalog()
            .unwrap()
            .operations()
            .iter()
            .map(|it| it.path.as_str());
        let mut others: BTreeSet<&str> = paths
            .filter(|path| !path.starts_with(IN_A_WORKSPACE))
            .filter_map(|path| path.strip_prefix("/api/")?.split('/').next())
            .collect();
        others.extend(UNDOCUMENTED);
        assert!(others.contains("workspaces") && others.contains("me"));
        assert!(AREAS.contains("pages") && AREAS.contains("search"));
        let both: Vec<_> = AREAS.intersection(&others).collect();
        assert!(both.is_empty(), "{both:?} would mean two things");
    }

    #[test]
    fn an_address_is_written_out_with_all_that_it_says() {
        let workspace = WorkspaceId::generate();
        let whole = |short: &str| {
            let short: Uri = short.parse().unwrap();
            assert!(is_short(short.path()), "{short}");
            in_full(&short, workspace).unwrap().to_string()
        };
        let at = format!("/api/workspaces/{}", workspace.0);
        assert_eq!(whole("/api/search"), format!("{at}/search"));
        assert_eq!(
            whole("/api/pages/a%2Fb/markdown?part=2&x=%20"),
            format!("{at}/pages/a%2Fb/markdown?part=2&x=%20")
        );
        assert_eq!(
            whole("http://[::1]:8080/api/tags"),
            format!("http://[::1]:8080{at}/tags")
        );
        for other in [
            "/api",
            "/api/",
            "/api/workspaces/x/pages",
            "/api/pagesx",
            "/api/token",
            "/pages",
            "/w/family/pages",
        ] {
            assert!(!is_short(other), "{other}");
        }
    }
}
