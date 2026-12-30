//! What a model gets of what a comment says: the Markdown alone. A route answers with the pieces of its line as well, for a
//! program that shows them, and a model would read every comment twice.

use serde_json::Value;
use zettel_ops::{Answer, Operation, Schemas};

use crate::reply::Reply;

/// The type that says what a comment says.
const SAID: &str = "CommentSaid";

/// Whether an answer of this route can have a comment in it, however deep.
pub(crate) fn are_in(route: &Operation, schemas: &Schemas) -> bool {
    match &route.answer {
        Answer::Json(shape) => {
            let mut types = schemas.reachable(shape.schema()).into_iter();
            types.any(|found| found.name() == SAID)
        }
        Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => false,
    }
}

/// The answer with each comment as Markdown only. All that the pieces say is in there.
pub(crate) fn as_markdown(answer: Reply) -> Reply {
    answer.with_each(leave_pieces_out)
}

fn leave_pieces_out(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(leave_pieces_out),
        Value::Object(fields) => {
            let is_twice = fields.get("kind").is_some_and(|kind| kind == "text")
                && fields.get("markdown").is_some_and(Value::is_string)
                && fields.get("text").is_some_and(Value::is_array);
            if is_twice {
                fields.remove("text");
            }
            fields.values_mut().for_each(leave_pieces_out);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;
    use zettel_api::TokenScope;

    use super::*;
    use crate::testing::{FakeApi, caller, catalog_of_the_api, run};
    use crate::tools::Tools;

    const ID: &str = "00000000-0000-7000-8000-000000000001";

    /// A comment as a route answers with it.
    fn comment(markdown: &str) -> Value {
        let text = json!([{ "type": "text", "text": markdown, "marks": [] }]);
        json!({ "id": ID, "by": { "kind": "gone" }, "edited_at": null,
                "said": { "kind": "text", "text": text, "markdown": markdown } })
    }

    /// The same as a model gets it.
    fn short(markdown: &str) -> Value {
        json!({ "id": ID, "by": { "kind": "gone" }, "edited_at": null,
                "said": { "kind": "text", "markdown": markdown } })
    }

    /// Nothing else that is called `text` goes: neither what a thread is about nor what cannot be read.
    #[test]
    fn a_comment_is_said_once_wherever_it_is() {
        let thread = |first: Value| json!({ "anchor": { "kind": "text", "quote": "all" }, "first": first, "last": null });
        let damaged = json!({ "said": { "kind": "unreadable" } });
        let answer = json!({ "threads": [thread(comment("**a**"))], "comments": [comment("b"), damaged],
                             "was": comment("c")["said"], "next": null });
        let answer = Reply::read(&answer.to_string().into()).unwrap();
        let expected = json!({ "threads": [thread(short("**a**"))], "comments": [short("b"), damaged],
                               "was": short("c")["said"], "next": null });
        assert_eq!(as_markdown(answer).into_value(), expected);
    }

    /// By the types of the API, so a new route that shows comments is among them by itself.
    #[test]
    fn the_tools_that_answer_with_comments_are_known_by_their_types() {
        let catalog = catalog_of_the_api();
        let tools = Tools::read(&catalog).unwrap();
        let with_comments = tools.all().iter().filter(|tool| tool.shows_comments());
        let names: BTreeSet<&str> = with_comments.map(|tool| tool.name()).collect();
        let expected = [
            "add_comment",
            "change_comment",
            "get_thread",
            "list_notifications",
            "list_threads",
            "set_thread_state",
        ];
        assert_eq!(names, BTreeSet::from(expected));
    }

    #[tokio::test]
    async fn a_model_reads_a_thread_as_markdown() {
        let caller = caller(TokenScope::Read);
        let route = format!(
            "GET /api/workspaces/{}/pages/{ID}/threads/{ID}",
            caller.workspace_id.0
        );
        let api = FakeApi::default().answers(route, 200, json!({ "comments": [comment("Yes.")] }));
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        let call = ("get_thread", json!({ "page_id": ID, "thread_id": ID }));
        let answer = run(&tools, call, &caller, &api).await.unwrap();
        assert_eq!(answer["comments"], json!([short("Yes.")]));
    }
}
