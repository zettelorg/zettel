//! Spaces that are called what somebody searches for. Whoever is told to look "in Recipes" searches for that, and a space is
//! no page: without this they would find nothing, and take it for the answer.

use zettel_api::{FoundSpace, SearchResponse, Space};
use zettel_db::Scope;
use zettel_find::{Certainty, Days, TitleHit, TitleIndex, TitleRow};
use zettel_text::title_words;

use super::wanted::Wanted;
use crate::app_error::AppError;
use crate::{AppState, Lane};

/// The spaces that the caller can open and that `wanted` names, the best first. None for a search that is limited to
/// something, and for a later part of one.
pub(super) async fn named(
    state: &AppState,
    scope: &Scope,
    wanted: &Wanted,
) -> Result<Vec<FoundSpace>, AppError> {
    if !wanted.is_first_look_at_everything() {
        return Ok(Vec::new());
    }
    let spaces = state.db().spaces(scope).await?;
    let text = wanted.text.clone();
    let cpu = &state.search().shared.cpu;
    let found = cpu.run(Lane::Search, move || fitting(spaces, &text));
    Ok(found.await?)
}

/// Those whose names fit, as a title does. If one has every word, a guess is only in its way. And a guess has to be one for
/// all of the text: a page is worth a look if it lacks a word, and a name of one or two words is then another name.
fn fitting(spaces: Vec<Space>, text: &str) -> Vec<FoundSpace> {
    let mut index = TitleIndex::default();
    index.replace((0..).zip(&spaces).map(|(number, space)| TitleRow {
        number,
        title: space.name.as_str().to_owned(),
        names: Vec::new(),
        age: Days::default(),
        above: None,
    }));
    let hits = index.search(text);
    let is_complete = |hit: &&TitleHit| hit.certainty == Certainty::Complete;
    let has_complete = hits.iter().any(|hit| is_complete(&hit));
    let words = |text: &str| title_words(text).words.len();
    let typed = words(text);
    let space = |number: u32| spaces.get(usize::try_from(number).ok()?);
    let found = hits.iter().filter_map(|hit| {
        let space = space(hit.number)?;
        let fits = is_complete(&hit) || !has_complete && words(space.name.as_str()) == typed;
        fits.then_some(space)
    });
    let found = found.map(|space| FoundSpace {
        id: space.id,
        name: space.name.clone(),
    });
    found.take(SearchResponse::MAX_SPACES).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zettel_api::SpaceId;

    use super::*;

    fn found(names: &[&str], text: &str) -> Vec<String> {
        let space = |name: &&str| {
            let space = json!({
                "id": SpaceId::generate(), "kind": { "kind": "team" }, "name": name, "icon": null,
                "sort_key": "a0", "level": "view", "assistant": "open",
            });
            serde_json::from_value(space).unwrap()
        };
        let found = fitting(names.iter().map(space).collect(), text);
        found.into_iter().map(|space| space.name.into()).collect()
    }

    #[test]
    fn a_space_is_found_as_a_title_is() {
        let names = ["Work", "Recipes", "Family recipes", "Garden"];
        assert_eq!(found(&names, "Recipes"), ["Recipes", "Family recipes"]);
        assert_eq!(found(&names, "recipe"), ["Recipes", "Family recipes"]);
        assert_eq!(found(&names, "family recipes"), ["Family recipes"]);
        // Nothing is called so, and this is what was meant.
        assert_eq!(found(&names, "gardn"), ["Garden"]);
        assert_eq!(found(&names, "familly recipes"), ["Family recipes"]);
        // Half of it is, more or less, and that is a search for something else.
        for other in ["gardn history", "work on the roof", "recipe for soup"] {
            assert_eq!(found(&names, other), Vec::<String>::new(), "{other}");
        }
        assert_eq!(found(&names, "invoice"), Vec::<String>::new());
        assert_eq!(found(&[], "work"), Vec::<String>::new());
    }

    #[test]
    fn only_a_few_are_named() {
        let names: Vec<_> = (0..20).map(|n| format!("Team {n}")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        assert_eq!(found(&names, "team").len(), SearchResponse::MAX_SPACES);
    }
}
