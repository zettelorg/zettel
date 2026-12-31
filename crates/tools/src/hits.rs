//! What a model gets of the pages that a search has found: what it takes to choose one of them. A person sees much more
//! at one look, and a model reads every word of it, twenty times in each answer.

use serde::Serialize;
use serde_json::{Value, json};
use zettel_api::{
    Edge, PageId, SearchCertainty, SearchHit, SearchReason, SearchSnippet, TextPart, Timestamp,
};
use zettel_ops::ITEMS;

use crate::page::{MORE, path_in_words};
use crate::reply::Reply;

/// The tool whose answer this is.
pub(crate) const SEARCH: &str = "search_pages";

/// Pages that say the same in other words.
const SIMILAR: &str = "similar";

/// Said beside what the route says about itself.
pub(crate) const ABOUT: &str = "Use it if you have no id: `{\"text\": \"invoice\"}`. Pages `without` a word come last. Without `text` the last \
     edited come first. `similar`, beside `limit`, may lack the words: read one before you rely on it. `spaces` have that name: see \
     `get_page_tree`.";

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
    /// The heading that the snippet stands under: `read_page` takes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    heading: Option<String>,
    edited_at: Timestamp,
    /// The length of its text.
    words: u32,
    /// Only for a page that does not have all that was typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    certainty: Option<SearchCertainty>,
    /// Words that were typed and that the page does not have.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    without: Vec<String>,
    /// It says something like what was typed. None of the words need be on it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    by_meaning: bool,
    url: String,
}

impl From<SearchHit> for ShortHit {
    fn from(hit: SearchHit) -> Self {
        Self {
            id: hit.id,
            title: hit.title.into(),
            found_as: hit.found_as.as_deref().map(plain),
            path: path_in_words(hit.path),
            snippet: hit.snippet.as_ref().map(piece),
            heading: hit.snippet.and_then(|snippet| snippet.heading),
            edited_at: hit.updated_at,
            words: hit.words,
            certainty: match hit.certainty {
                SearchCertainty::Complete => None,
                SearchCertainty::Guessed => Some(SearchCertainty::Guessed),
            },
            by_meaning: hit.reason == SearchReason::ByMeaning,
            without: match hit.reason {
                SearchReason::Without { words } => words,
                SearchReason::AsTyped | SearchReason::Respelled | SearchReason::ByMeaning => {
                    Vec::new()
                }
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
    for list in [ITEMS, SIMILAR] {
        let Some(hits) = answer.get(list) else {
            continue;
        };
        match serde_json::from_slice::<Vec<SearchHit>>(hits) {
            Ok(hits) => {
                let hits: Vec<Value> = hits
                    .into_iter()
                    .map(|hit| json!(ShortHit::from(hit)))
                    .collect();
                answer.insert(list, hits);
            }
            // It is the answer all the same.
            Err(error) => tracing::error!(%error, "a search does not answer with its type"),
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(certainty: &str, snippet: &Value) -> Value {
        let id = "00000000-0000-7000-8000-000000000001";
        json!({
            "id": id, "title": "Pea soup", "kind": "page",
            "parent_page_id": null, "space_id": id, "in_space_id": id, "detached": false, "sort_key": "a0",
            "other_names": [], "icon": null, "level": "edit", "updated_at": "2026-12-25T15:04:05Z",
            "edited_by": null, "is_public": false,
            "title_parts": [{ "text": "Pea ", "emphasis": "plain" }, { "text": "soup", "emphasis": "matched" }],
            "found_as": null,
            "path": [{ "step": "space", "name": "Family" }, { "step": "hidden" }, { "step": "page", "title": "Recipes" }],
            "snippet": snippet,
            "reason": { "why": "as_typed" },
            "certainty": certainty,
            "coverage": "whole",
            "found_in": ["title", "text"],
            "words": 120,
            "url": "https://notes.example.org/p/1",
        })
    }

    #[test]
    fn a_hit_has_what_it_takes_to_choose_a_page() {
        let snippet = json!({
            "parts": [{ "text": "a hot ", "emphasis": "plain" }, { "text": "soup", "emphasis": "matched" }],
            "start": "cut", "end": "whole", "heading": "Winter",
        });
        let mut guessed = hit("guessed", &Value::Null);
        guessed["reason"] = json!({ "why": "without", "words": ["cold"] });
        let whole = json!({ "items": [hit("complete", &snippet), guessed], "next": null });
        let answer = Reply::read(&whole.to_string().into()).unwrap();
        let mut expected = json!({
            "id": "00000000-0000-7000-8000-000000000001",
            "title": "Pea soup",
            "path": ["Family", "…", "Recipes"],
            "snippet": "…a hot soup",
            "heading": "Winter",
            "words": 120,
            "edited_at": "2026-12-25T15:04:05.000000Z",
            "url": "https://notes.example.org/p/1",
        });
        let short = shorten(answer).into_value();
        assert_eq!(short["items"][0], expected);
        assert!(short["next"].is_null());
        for key in ["snippet", "heading"] {
            expected.as_object_mut().unwrap().remove(key);
        }
        expected["certainty"] = json!("guessed");
        expected["without"] = json!(["cold"]);
        assert_eq!(short["items"][1], expected);
        let mut near = hit("guessed", &Value::Null);
        near["reason"] = json!({ "why": "by_meaning" });
        let answer = json!({ "items": [], "similar": [near], "next": null });
        let answer = shorten(Reply::read(&answer.to_string().into()).unwrap()).into_value();
        assert_eq!(answer["similar"][0]["by_meaning"], true);
        assert!(short.to_string().len() * 2 < whole.to_string().len());
    }
}
