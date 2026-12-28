//! What is asked about the rows of a database.

use serde_json::{Value, json};
use uuid::Uuid;

use super::truth::Truth;

/// A question for rows, or for how many there are: by the first view, by each view there is in either
/// workspace, and by one that is not there. No id goes with a question, though it names a view: who may know of
/// that is decided by the database in the path, which the question is asked of as well.
pub(super) fn questions(truth: &Truth, counts: bool) -> Vec<(Option<Uuid>, Value)> {
    let asked = |by: Value| {
        let today = json!({ "today": "utc" });
        if counts {
            json!({ "by": by, "today": today })
        } else {
            json!({ "by": by, "wanted": { "wanted": "first" }, "today": today })
        }
    };
    let views = truth.databases.views.iter().map(|(_, view)| *view);
    let by_view = views.chain([Uuid::now_v7()]);
    let by_view = by_view.map(|view| asked(json!({ "by": "view", "view_id": view })));
    let first = asked(json!({ "by": "first_view" }));
    [first]
        .into_iter()
        .chain(by_view)
        .map(|it| (None, it))
        .collect()
}
