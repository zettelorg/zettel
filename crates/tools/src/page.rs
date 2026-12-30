//! A page on its way to a model: a long one in parts, and its path as the names that it is made of.

use serde_json::Value;
use zettel_api::{PartNumber, PathStep};

use crate::JsonObject;
use crate::reply::Reply;

/// The tool that gives the text of a page.
pub(crate) const READ: &str = "read_page";

/// The argument of [`READ`] that asks for one part.
const PART: &str = "part";

/// The field that says where a page is, in every answer that is about one page. That of a copy has its page one level down, in
/// [`COPY`].
const PATH: &str = "path";
const COPY: &str = "page";

/// Said beside what the route says about itself.
pub(crate) const ABOUT: &str = "Here you get part 1 if you leave out `part`. If `parts` is more than 1, ask for the others. `get_page_tree` has the \
     subpages after the first 50; a `count` of 1000 stands for that many or more.";

/// What stands for something that is left out, or that the caller cannot open.
pub(crate) const MORE: &str = "…";

/// The route gives all of a page to whoever names no part, and that can be far more than a client puts before its model.
pub(crate) fn ask_for_a_part(arguments: &mut JsonObject) {
    let part = arguments.entry(PART).or_insert(Value::Null);
    if part.is_null() {
        *part = PartNumber::MIN.get().into();
    }
}

/// From the space down.
pub(crate) fn path_in_words(path: Vec<PathStep>) -> Vec<String> {
    let words = path.into_iter().map(|step| match step {
        PathStep::Space { name } => name.into(),
        PathStep::Page { title } => title.into(),
        PathStep::Hidden => MORE.to_owned(),
    });
    words.collect()
}

/// The answer of a tool with the path of its page as a search has it. An answer without one stays as it is: it is about no
/// page, or about a change that was made before, which says less.
pub(crate) fn with_path_in_words(mut answer: Reply) -> Reply {
    let copy = answer.get(COPY).map(Reply::read);
    if let Some(copy) = copy.flatten().filter(|copy| copy.get(PATH).is_some()) {
        answer.put(COPY, &with_path_in_words(copy));
    }
    let Some(path) = answer.get(PATH) else {
        return answer;
    };
    match serde_json::from_slice::<Vec<PathStep>>(path) {
        Ok(path) => answer.insert(PATH, path_in_words(path)),
        // It is the answer all the same.
        Err(error) => tracing::error!(%error, "a page does not say with its type where it is"),
    }
    answer
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zettel_api::TokenScope;

    use super::*;
    use crate::testing::{FakeApi, caller, catalog_of_the_api, run};
    use crate::tools::Tools;

    const PAGE: &str = "00000000-0000-7000-8000-000000000001";

    fn answer(part: u16) -> Value {
        let path = json!([{ "step": "space", "name": "Family" }, { "step": "hidden" }, { "step": "page", "title": "Recipes" }]);
        json!({ "id": PAGE, "path": path, "markdown": "Peas\n", "part": part, "parts": 3 })
    }

    #[tokio::test]
    async fn a_model_gets_the_first_part_unless_it_names_another() {
        let caller = caller(TokenScope::Read);
        let route = format!(
            "GET /api/workspaces/{}/pages/{PAGE}/markdown",
            caller.workspace_id.0
        );
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        for (asked, part) in [
            (json!({}), 1),
            (json!({ "part": null }), 1),
            (json!({ "part": 2 }), 2),
        ] {
            let fake =
                FakeApi::default().answers(format!("{route}?part={part}"), 200, answer(part));
            let mut asked = asked;
            asked["page_id"] = json!(PAGE);
            let read = run(&tools, (READ, asked), &caller, &fake).await.unwrap();
            assert_eq!(read["part"], part);
            assert_eq!(read["path"], json!(["Family", "…", "Recipes"]));
            assert_eq!(read["markdown"], "Peas\n");
        }
    }

    #[test]
    fn an_answer_without_a_path_stays_as_it_is() {
        let done = Reply::done();
        assert_eq!(
            with_path_in_words(done).into_value(),
            json!({ "done": true })
        );
    }

    #[test]
    fn a_copy_says_where_it_is_like_every_other_page() {
        let copied = json!({ "page": answer(1), "left_out": 2 });
        let copied = Reply::read(&copied.to_string().into()).unwrap();
        let copied = with_path_in_words(copied).into_value();
        assert_eq!(copied["page"]["path"], json!(["Family", "…", "Recipes"]));
        assert_eq!(
            (&copied["page"]["id"], &copied["left_out"]),
            (&json!(PAGE), &json!(2))
        );
    }
}
