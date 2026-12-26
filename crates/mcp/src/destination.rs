//! Where a change goes, in words: "Read by 5 people, 1 of them a guest: Family / Recipes".
//!
//! People approve a call by looking at its arguments, and an id says nothing to them. So whatever writes takes
//! this line as an argument, and it is compared with the truth: a model that has it wrong writes nothing.
//! The numbers come first, so no title can push them out of sight or take their place.

use serde_json::{Map, Value};
use uuid::Uuid;
use zettel_api::{Audience, Page, ParentRef, Placement};
use zettel_ops::{Asked, Effect, Fields, Method, Operation};

use crate::api::Api;
use crate::consent::is_asked;
use crate::failure::{Failure, ToolProblem};
use crate::input::{Call, DESTINATION};
use crate::text;

/// How many pages of a path the line names, the nearest ones. Each takes a request.
const PATH: usize = 5;

/// Routes that change a page and put nothing on it that anybody could read there.
const WRITE_NOTHING: [&str; 3] = ["trash_page", "tag_page", "untag_page"];

/// How to find out what a tool writes to. Whatever changes a page is asked for its destination, unless it is
/// in the list above, so a new route is asked without anybody thinking of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Goes {
    /// To the page in the path.
    ToThePage,
    /// Into what the page is in: a copy goes beside the original.
    BesideThePage,
    /// Into what this field names. Without the field, to the page in the path.
    Into { field: String, asked: Asked },
}

/// A place where people read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Page(Uuid),
    /// The top of a space.
    Space(Uuid),
}

impl Goes {
    /// `None` for what writes nowhere in particular.
    pub(crate) fn of(operation: &Operation, fields: Option<&Fields>) -> Option<Self> {
        let id = operation.id.as_str();
        let writes = match operation.effect {
            Effect::Add | Effect::Change => !WRITE_NOTHING.contains(&id),
            Effect::Read | Effect::Share | Effect::Destroy => false,
        };
        if !writes {
            return None;
        }
        if id == "duplicate_page" {
            return Some(Self::BesideThePage);
        }
        let is_place = |of: &zettel_ops::SchemaRef| of.name() == "ParentRef";
        let mut fields = fields.into_iter().flat_map(|fields| &fields.all);
        if let Some(place) = fields.find(|it| it.of.as_ref().is_some_and(is_place)) {
            return Some(Self::Into {
                field: place.name.clone(),
                asked: place.asked.clone(),
            });
        }
        let is_about_a_page = operation.path.placeholders().any(|name| name == "page_id");
        is_about_a_page.then_some(Self::ToThePage)
    }

    /// Goes on only if `said` is the line of the place that `call` writes to.
    pub(crate) async fn compare(
        &self,
        said: Option<&Value>,
        call: &Call,
        api: &Api<'_>,
    ) -> Result<(), Failure> {
        let line = line(self.place(call, api).await?, api).await?;
        if said.and_then(Value::as_str) == Some(&line) {
            return Ok(());
        }
        let message = "nothing was changed: `destination` does not say who reads that place now. The right \
                       line is in this answer. If these people may read what you write, call again with it";
        let failure = Failure::new(ToolProblem::DestinationChanged, message);
        Err(failure.and("field", DESTINATION).and(DESTINATION, line))
    }

    async fn place(&self, call: &Call, api: &Api<'_>) -> Result<Place, Failure> {
        let page = || call.page.ok_or_else(Failure::internal);
        match self {
            Self::ToThePage => Ok(Place::Page(page()?)),
            Self::BesideThePage => {
                let page = page()?;
                let found = get_page(page, api).await?;
                Ok(match (found.node.placement, found.node.space_id) {
                    (Placement::Child { parent_id }, _) => Place::Page(parent_id.0),
                    (Placement::Root, Some(space)) => Place::Space(space.0),
                    // The caller cannot see what it is in, and so cannot copy it there either.
                    (Placement::Root, None) | (Placement::Detached, _) => Place::Page(page),
                })
            }
            Self::Into { field, asked } => {
                let nothing = Map::new();
                let body = call.body.as_ref().unwrap_or(&nothing);
                if !is_asked(asked, body) {
                    return Ok(Place::Page(page()?));
                }
                let place = body.get(field).cloned().unwrap_or_default();
                let place: ParentRef = serde_json::from_value(place)
                    .map_err(|error| Failure::bad_request(format!("`{field}`: {error}"), field))?;
                Ok(match place {
                    ParentRef::Page { page_id } => Place::Page(page_id.0),
                    ParentRef::Space { space_id } => Place::Space(space_id.0),
                })
            }
        }
    }
}

/// The line for a page, for answers about it.
pub(crate) async fn of_page(page: Uuid, api: &Api<'_>) -> Result<String, Failure> {
    line(Place::Page(page), api).await
}

async fn line(place: Place, api: &Api<'_>) -> Result<String, Failure> {
    let (path, audience) = match place {
        Place::Page(page) => tokio::try_join!(path_to(page, api), audience("pages", page, api))?,
        Place::Space(space) => (Path::default(), audience("spaces", space, api).await?),
    };
    Ok(in_words(&audience, &path))
}

/// The titles of a page and of what it is in, from the top.
#[derive(Debug, Default)]
struct Path {
    titles: Vec<String>,
    /// Something is above the first one: too much to name, or a page that the caller cannot see.
    is_cut: bool,
}

async fn path_to(page: Uuid, api: &Api<'_>) -> Result<Path, Failure> {
    let mut titles = Vec::new();
    let mut above = Placement::Child {
        parent_id: zettel_api::PageId(page),
    };
    while let (Placement::Child { parent_id }, true) = (above, titles.len() < PATH) {
        let found = get_page(parent_id.0, api).await?;
        titles.push(found.node.title.as_str().to_owned());
        above = found.node.placement;
    }
    titles.reverse();
    Ok(Path {
        titles,
        is_cut: above != Placement::Root,
    })
}

async fn get_page(page: Uuid, api: &Api<'_>) -> Result<Page, Failure> {
    get(format!("pages/{page}"), api).await
}

async fn audience(what: &str, id: Uuid, api: &Api<'_>) -> Result<Audience, Failure> {
    get(format!("{what}/{id}/audience"), api).await
}

/// Asks the API as the caller, so the line says nothing that they could not find out.
async fn get<T: serde::de::DeserializeOwned>(path: String, api: &Api<'_>) -> Result<T, Failure> {
    let workspace = api.caller.workspace_id.0;
    let answer = api.send(Call {
        method: Method::Get,
        uri: format!("/api/workspaces/{workspace}/{path}"),
        body: None,
        page: None,
    });
    serde_json::from_value(answer.await?).map_err(|error| {
        tracing::error!(%error, "a route does not answer with its type");
        Failure::internal()
    })
}

fn in_words(audience: &Audience, path: &Path) -> String {
    let people = match audience.readers {
        1 => "1 person".to_owned(),
        readers => format!("{readers} people"),
    };
    let guests = match audience.guests {
        0 => String::new(),
        1 => ", 1 of them a guest".to_owned(),
        guests => format!(", {guests} of them guests"),
    };
    let space = match &audience.space {
        Some(space) => text::title(space.as_str()),
        None => "(a space you cannot open)".to_owned(),
    };
    let cut = path.is_cut.then(|| "…".to_owned());
    let titles = path.titles.iter().map(|title| text::title(title));
    let place: Vec<_> = [space].into_iter().chain(cut).chain(titles).collect();
    format!("Read by {people}{guests}: {}", place.join(" / "))
}

#[cfg(test)]
#[path = "destination_tests.rs"]
mod tests;
