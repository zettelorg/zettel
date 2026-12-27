//! The question before something that cannot be taken back. It shows everything that decides what happens,
//! so that a yes is a yes to that.

use std::time::Duration;

use clap::ArgMatches;
use serde_json::Value;

use crate::arguments::{Flag, Said, YES, inside};
use crate::client::{Client, GET_PAGE};
use crate::path::Segment;
use crate::problem::Problem;
use crate::terminal;
use crate::text::Clean;

/// Name and value of one thing that was chosen.
pub(crate) type Detail = (String, String);

const HIDDEN: &str = "(not shown)";
const UNKNOWN: &str = "(this ztl does not know what this is)";

pub(crate) struct Question<'a> {
    /// What is about to happen, in a sentence.
    pub(crate) what: &'a str,
    /// The command or the request.
    pub(crate) how: String,
    /// The server, and the workspace if there is one.
    pub(crate) place: String,
    pub(crate) details: Vec<Detail>,
}

impl Question<'_> {
    /// Goes on only if the person at the terminal agrees.
    pub(crate) fn agreed(&self) -> Result<(), Problem> {
        if terminal::agrees(&self.text())? {
            return Ok(());
        }
        Err(Problem::Declined)
    }

    fn text(&self) -> String {
        let line = |text: &str| Clean::line(text).as_str().to_owned();
        let mut lines = vec![
            line(self.what),
            format!("  {}", line(&self.how)),
            format!("  at {}", line(&self.place)),
        ];
        let details = self.details.iter();
        lines.extend(details.map(|(name, value)| format!("  {}: {}", line(name), line(value))));
        lines.push("Go on?".to_owned());
        lines.join("\n")
    }
}

/// Who has to agree before something that cannot be taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Consent {
    /// Said before, with `--yes`.
    Given,
    /// The person at the terminal.
    Asked,
}

impl Consent {
    /// Fails before anything is read or sent if there is nobody to ask.
    pub(crate) fn needed(matches: &ArgMatches) -> Result<Self, Problem> {
        if matches.get_flag(YES) {
            return Ok(Self::Given);
        }
        if terminal::is_there() {
            return Ok(Self::Asked);
        }
        Err(Problem::usage(
            "this cannot be taken back, and there is nobody to ask here: say --yes to do it",
        ))
    }
}

/// How long the question waits for a title.
const PATIENCE: Duration = Duration::from_secs(5);

/// The title of the page that a path is about, because an id says nothing. Without an answer there is none:
/// the question is asked in any case.
pub(crate) async fn title(client: &Client<'_>, path: &[(&str, Segment)]) -> Option<Detail> {
    path.iter().find(|(name, _)| *name == "page_id")?;
    let page = client.send(&GET_PAGE, path, &());
    let page = tokio::time::timeout(PATIENCE, page).await.ok()?.ok()?;
    let title = Clean::line(page.node.title.as_str()).cut(200);
    let title = match title.as_str() {
        "" => "(a page without a title)".to_owned(),
        title => format!("\"{title}\""),
    };
    Some(("page".to_owned(), title))
}

/// What a body says, by the names that its flags have. A secret is only named, and so is what may be one: a
/// field that this program does not know.
pub(crate) fn details(flags: &[Flag], body: &Value) -> Vec<Detail> {
    // By their names, whatever order `serde_json` keeps.
    let mut body = body.clone();
    body.sort_all_objects();
    let mut all = Vec::new();
    collect(flags, &body, "", &mut all);
    all
}

fn collect(flags: &[Flag], value: &Value, path: &str, all: &mut Vec<Detail>) {
    let flag = flags.iter().find(|it| it.path == path);
    let is_object = path.is_empty() || flag.is_some_and(|it| it.said == Said::Parts);
    if let (true, Some(fields)) = (is_object, value.as_object()) {
        for (name, value) in fields {
            collect(flags, value, &inside(path, name), all);
        }
        return;
    }
    let shown = match flag.map(|it| &it.said) {
        Some(Said::Hidden(_)) => HIDDEN.to_owned(),
        Some(Said::Value(_) | Said::Several(_)) => plain(value),
        Some(Said::Parts) if value.is_null() => plain(value),
        Some(Said::Parts) | None => UNKNOWN.to_owned(),
    };
    let name = if path.is_empty() { "body" } else { path };
    all.push((name.replace('_', "-"), shown));
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => "nothing".to_owned(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::arguments::flags;
    use crate::document;

    fn shown(id: &str, body: &Value) -> Vec<String> {
        let catalog = document::catalog().unwrap();
        let operation = catalog.find(id).unwrap();
        let flags = flags(catalog.schemas(), &operation.body);
        let details = details(&flags, body).into_iter();
        details
            .map(|(name, value)| format!("{name}: {value}"))
            .collect()
    }

    #[test]
    fn everything_that_was_chosen_is_shown_but_no_secret() {
        assert_eq!(
            shown(
                "accept_invite",
                &json!({
                    "token": "abc",
                    "account": { "kind": "new", "with": { "email": "ana@example.org", "password": "horse" } },
                })
            ),
            [
                "account.kind: new",
                "account.with.email: ana@example.org",
                "account.with.password: (not shown)",
                "token: (not shown)",
            ]
        );
        assert_eq!(
            shown(
                "create_space",
                &json!({ "everyone": null, "name": "x", "pin": { "a": "s3cret" } })
            ),
            [
                "everyone: nothing",
                "name: x",
                "pin: (this ztl does not know what this is)",
            ]
        );
        assert_eq!(
            shown("create_space", &json!(["s3cret"])),
            ["body: (this ztl does not know what this is)"]
        );
    }

    #[test]
    fn a_value_cannot_look_like_another_line() {
        let question = Question {
            what: "Shares it.",
            how: "ztl x".to_owned(),
            place: "here".to_owned(),
            details: vec![("name".to_owned(), "a\n  level: view\u{1b}".to_owned())],
        };
        assert_eq!(
            question.text(),
            "Shares it.\n  ztl x\n  at here\n  name: a   level: view\nGo on?"
        );
    }
}
