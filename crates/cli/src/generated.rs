//! Runs a command that was made from a route.

use clap::ArgMatches;
use serde_json::Value;
use zettel_ops::{Answer, Catalog, Named, Operation, Parameter, Place, Shape};

use crate::arguments::{ALL, WORKSPACE, flag, parameter_how};
use crate::body::Draft;
use crate::client::Client;
use crate::confirm::agreed;
use crate::credentials::{self, Wanted};
use crate::output::{self, Form};
use crate::problem::Problem;
use crate::profile::Target;
use crate::tree::{asks_first, is_in_workspace};
use crate::value::Json;
use crate::workspace;

pub(crate) async fn run(
    catalog: &Catalog,
    operation: &Operation,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let mut given = Given::new(catalog, operation, matches)?;
    let draft = Draft::new(catalog.schemas(), &operation.body, matches)?;
    let target = Target::find(matches)?;
    if asks_first(operation) {
        agreed(matches, &question(operation, &given, &target))?;
    }
    let credential = credentials::find(&target, Wanted::by(operation))?;
    let client = Client::new(target.server.clone(), credential.clone(), catalog)?;
    if is_in_workspace(operation) {
        let id = workspace::id(&client, &target, credential.as_ref()).await?;
        given.path.push((WORKSPACE, id));
    }
    let body = draft.complete()?;
    let part = Part::of(operation);
    loop {
        let (path, query) = (pairs(&given.path), pairs(&given.query));
        let answer = client.call(operation, &path, &query, body.clone()).await?;
        let Some(json) = answer else {
            return Ok(());
        };
        let Some(part) = &part else {
            return form.answer(&json);
        };
        let Some(next) = part.write(form, &json)? else {
            return Ok(());
        };
        if !matches.get_flag(ALL) {
            let go_on = flag(part.parameter);
            output::note(&format!(
                "There is more: add {go_on} {next}, or --all for everything"
            ));
            return Ok(());
        }
        given.go_on(part.parameter, next)?;
    }
}

/// What stands in the address.
struct Given<'a> {
    path: Vec<(&'a str, String)>,
    query: Vec<(&'a str, String)>,
}

impl<'a> Given<'a> {
    fn new(
        catalog: &Catalog,
        operation: &'a Operation,
        matches: &ArgMatches,
    ) -> Result<Self, Problem> {
        let mut given = Self {
            path: Vec::new(),
            query: Vec::new(),
        };
        for parameter in operation
            .parameters
            .iter()
            .filter(|it| it.name != WORKSPACE)
        {
            let name = parameter.name.as_str();
            match (value(parameter, matches)?, parameter.place) {
                (Some(value), Place::Path) => given.path.push((name, value)),
                (Some(value), Place::Query) => given.query.push((name, value)),
                (None, _) if parameter.required => {
                    let how = parameter_how(catalog.schemas(), parameter);
                    return Err(Problem::usage(format!("say {how}")));
                }
                (None, _) => {}
            }
        }
        Ok(given)
    }

    /// Asks for the next part from now on.
    fn go_on(&mut self, parameter: &'a str, next: String) -> Result<(), Problem> {
        let before = self.query.iter_mut().find(|(name, _)| *name == parameter);
        match before {
            // Following it would never end.
            Some((_, value)) if *value == next => Err(Problem::Other(
                "the server sent the same part twice, so this stops here".to_owned(),
            )),
            Some((_, value)) => {
                *value = next;
                Ok(())
            }
            None => {
                self.query.push((parameter, next));
                Ok(())
            }
        }
    }
}

fn pairs<'v>(owned: &'v [(&'v str, String)]) -> Vec<(&'v str, &'v str)> {
    owned
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

/// A list is `a,b,c` in the address, so a value with a comma would be taken for two.
fn value(parameter: &Parameter, matches: &ArgMatches) -> Result<Option<String>, Problem> {
    let Some(values) = matches.get_many::<Value>(&parameter.name) else {
        return Ok(None);
    };
    let values: Vec<String> = values.map(plain).collect();
    match parameter.value {
        Named::List(_) if values.iter().any(|value| value.contains(',')) => {
            Err(Problem::usage(format!(
                "say {} once for each value, without commas",
                flag(&parameter.name)
            )))
        }
        Named::One(_) | Named::List(_) => Ok(Some(values.join(","))),
    }
}

/// A value as it stands in an address: text without quotes.
fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn question(operation: &Operation, given: &Given<'_>, target: &Target) -> String {
    let values = given
        .path
        .iter()
        .chain(&given.query)
        .map(|(_, value)| value.as_str());
    let command = [operation.group.as_str(), &operation.verb]
        .into_iter()
        .chain(values);
    let command = command.collect::<Vec<_>>().join(" ");
    let place = match &target.workspace {
        Some(workspace) if is_in_workspace(operation) => {
            format!("{} in the workspace {workspace}", target.server)
        }
        Some(_) | None => target.server.to_string(),
    };
    format!("{}\n  {command}\n  at {place}", operation.summary)
}

/// Where the list is in an answer that is one part of a longer one, and how to ask for the next.
struct Part<'a> {
    items: &'a str,
    next: &'a str,
    parameter: &'a str,
}

impl<'a> Part<'a> {
    fn of(operation: &'a Operation) -> Option<Self> {
        match &operation.answer {
            Answer::Json(Shape::Part {
                items,
                next,
                parameter,
                ..
            }) => Some(Self {
                items,
                next,
                parameter,
            }),
            Answer::Json(Shape::One(_) | Shape::List(_))
            | Answer::Nothing
            | Answer::Bytes(_)
            | Answer::Socket
            | Answer::Redirect => None,
        }
    }

    /// Writes the part, and says what to ask for to get the next one.
    fn write(&self, form: Form, json: &str) -> Result<Option<String>, Problem> {
        let mut value: Json = serde_json::from_str(json)
            .map_err(|error| Problem::Other(format!("the answer cannot be read: {error}")))?;
        let next = value.take(self.next);
        match form {
            Form::Json => form.answer(json)?,
            Form::Text => {
                let items = value.take(self.items);
                // What else is in the answer, besides the list.
                output::text(&value)?;
                output::text(&items.unwrap_or(Json::List(Vec::new())))?;
            }
        }
        Ok(match next {
            Some(Json::Text(next) | Json::Plain(next)) => Some(next),
            Some(Json::Null | Json::List(_) | Json::Object(_)) | None => None,
        })
    }
}
