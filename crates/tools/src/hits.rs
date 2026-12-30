//! What a model gets of the pages that a search has found: what it takes to choose one of them. A person sees much more
//! at one look, and a model reads every word of it, twenty times in each answer.

use serde::Serialize;
use serde_json::{Value, json};
use zettel_api::{
    Edge, PageId, PathStep, SearchCertainty, SearchHit, SearchSnippet, TextPart, Timestamp,
};

use crate::reply::Reply;

/// The tool whose answer this is.
pub(crate) const SEARCH: &str = "search_pages";

/// The field that has the pages.
const HITS: &str = "hits";

/// Said beside what the route says about itself.
pub(crate) const ABOUT: &str =
    "The answer says of each page what it takes to choose one. `get_page` has the rest.";

/// What stands for something that is left out, or that the caller cannot open.
const MORE: &str = "…";

#[derive(Debug, Serialize)]
struct ShortHit {
    id: PageId,
    title: String,
    /// The other name that it was found by.
    #[serde(skip_serializing_if = "Option::is_none")]
    found_as: Option<String>,
    /// From the space down.
    path: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snippet: Option<String>,
    edited_at: Timestamp,
    /// Only for a page that does not have all that was typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    certainty: Option<SearchCertainty>,
    url: String,
}

impl From<SearchHit> for ShortHit {
    fn from(hit: SearchHit) -> Self {
        let path = hit.path.into_iter().map(|step| match step {
            PathStep::Space { name } => name.into(),
            PathStep::Page { title } => title.into(),
            PathStep::Hidden => MORE.to_owned(),
        });
        Self {
            id: hit.page.id,
            title: hit.page.title.into(),
            found_as: hit.name.as_deref().map(plain),
            path: path.collect(),
            snippet: hit.snippet.as_ref().map(piece),
            edited_at: hit.page.updated_at,
            certainty: match hit.certainty {
                SearchCertainty::Complete => None,
                SearchCertainty::Guessed => Some(SearchCertainty::Guessed),
            },
            url: hit.url,
        }
    }
}

fn plain(parts: &[TextPart]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

fn piece(snippet: &SearchSnippet) -> String {
    let end = |edge| match edge {
        Edge::Whole => "",
        Edge::Cut => MORE,
    };
    let text = plain(&snippet.parts);
    format!("{}{text}{}", end(snippet.start), end(snippet.end))
}

/// The answer of a search with less about each page.
pub(crate) fn shorten(mut answer: Reply) -> Reply {
    let Some(hits) = answer.get(HITS) else {
        return answer;
    };
    match serde_json::from_slice::<Vec<SearchHit>>(hits) {
        Ok(hits) => {
            let hits: Vec<Value> = hits
                .into_iter()
                .map(|hit| json!(ShortHit::from(hit)))
                .collect();
            answer.insert(HITS, hits);
        }
        // It is the answer all the same.
        Err(error) => tracing::error!(%error, "a search does not answer with its type"),
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(certainty: &str, snippet: &Value) -> Value {
        let id = "00000000-0000-7000-8000-000000000001";
        json!({
            "page": {
                "id": id, "space_id": id, "placement": { "at": "root" }, "position": "a0", "kind": "page",
                "title": "Pea soup",
                "other_names": [], "icon": null, "level": "edit", "updated_at": "2026-12-25T15:04:05Z",
                "edited_by": null, "is_public": false,
            },
            "title": [{ "text": "Pea ", "emphasis": "plain" }, { "text": "soup", "emphasis": "matched" }],
            "name": null,
            "path": [{ "step": "space", "name": "Family" }, { "step": "hidden" }, { "step": "page", "title": "Recipes" }],
            "snippet": snippet,
            "reason": { "why": "as_typed" },
            "certainty": certainty,
            "coverage": "whole",
            "url": "https://notes.example.org/p/1",
        })
    }

    #[test]
    fn a_hit_has_what_it_takes_to_choose_a_page() {
        let snippet = json!({
            "parts": [{ "text": "a hot ", "emphasis": "plain" }, { "text": "soup", "emphasis": "matched" }],
            "start": "cut", "end": "whole",
        });
        let whole = json!({ "hits": [hit("complete", &snippet), hit("guessed", &Value::Null)], "next": null });
        let answer = Reply::read(&whole.to_string().into()).unwrap();
        let mut expected = json!({
            "id": "00000000-0000-7000-8000-000000000001",
            "title": "Pea soup",
            "path": ["Family", "…", "Recipes"],
            "snippet": "…a hot soup",
            "edited_at": "2026-12-25T15:04:05.000000Z",
            "url": "https://notes.example.org/p/1",
        });
        let short = shorten(answer).into_value();
        assert_eq!(short["hits"][0], expected);
        assert!(short["next"].is_null());
        expected.as_object_mut().unwrap().remove("snippet");
        expected["certainty"] = json!("guessed");
        assert_eq!(short["hits"][1], expected);
        assert!(short.to_string().len() * 2 < whole.to_string().len());
    }
}
