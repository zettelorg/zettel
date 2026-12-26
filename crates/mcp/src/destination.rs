//! The line that a change of a page will have to have, for the answers about that page: so a model that has read
//! it can write to it without asking first. It is made of what the caller can find out with the same token.
//! Where two pages look the same it is not the right one: then the refusal says which of them it is.

use serde::de::DeserializeOwned;
use uuid::Uuid;
use zettel_api::{Audience, Page, PageId, Placement, Timestamp};
use zettel_ops::Method;

use crate::api::Api;
use crate::failure::Failure;
use crate::input::Call;
use crate::words::{self, Mark};

/// How many pages of a path the line names, the nearest ones. The server names as many.
const PATH: usize = 5;

/// The line about text that goes to `page`.
pub(crate) async fn of_page(page: Uuid, api: &Api<'_>) -> Result<String, Failure> {
    let audience = get::<Audience>(format!("pages/{page}/audience"), api);
    let (path, audience) = tokio::try_join!(path_to(page, api), audience)?;
    let space = audience.space.as_ref().map(|space| (space.as_str(), None));
    let mut made = (path.is_cut || space.is_none()).then_some(path.top_made);
    let titles = path.titles.iter();
    let titles = titles.map(|title| (title.as_str(), made.take().flatten().map(Mark::Made)));
    let place = words::place(space, path.is_cut, titles);
    Ok(words::writes_to(
        &place,
        (audience.readers, audience.guests),
    ))
}

/// The titles of a page and of what it is in, from the top.
#[derive(Debug)]
struct Path {
    titles: Vec<String>,
    /// Something is above the first one: too much to name, or a page that the caller cannot see.
    is_cut: bool,
    /// When the first one was made.
    top_made: Option<Timestamp>,
}

async fn path_to(page: Uuid, api: &Api<'_>) -> Result<Path, Failure> {
    let mut titles = Vec::new();
    let mut top_made = None;
    let mut above = Placement::Child {
        parent_id: PageId(page),
    };
    while let (Placement::Child { parent_id }, true) = (above, titles.len() < PATH) {
        let found: Page = get(format!("pages/{}", parent_id.0), api).await?;
        titles.push(found.node.title.as_str().to_owned());
        above = found.node.placement;
        top_made = Some(found.created_at);
    }
    titles.reverse();
    Ok(Path {
        titles,
        is_cut: above != Placement::Root,
        top_made,
    })
}

/// Asks the API as the caller, so the line says nothing that they could not find out.
async fn get<T: DeserializeOwned>(path: String, api: &Api<'_>) -> Result<T, Failure> {
    let workspace = api.caller.workspace_id.0;
    let answer = api.send(Call {
        method: Method::Get,
        uri: format!("/api/workspaces/{workspace}/{path}"),
        body: None,
        page: None,
        approval: None,
    });
    serde_json::from_value(answer.await?).map_err(|error| {
        tracing::error!(%error, "a route does not answer with its type");
        Failure::internal()
    })
}

#[cfg(test)]
#[path = "destination_tests.rs"]
mod tests;
