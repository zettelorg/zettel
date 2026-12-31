//! Runs a command that was made from a route.

use std::collections::HashSet;

use clap::ArgMatches;
use serde_json::Value;
use zettel_ops::{
    AFTER, Answer, Catalog, ITEMS, NEXT, Named, Operation, Parameter, Parts, Place, Shape,
};

use crate::aftermath::Aftermath;
use crate::arguments::{ALL, WORKSPACE, flag, parameter_how};
use crate::body::Draft;
use crate::client::{Client, Delivered};
use crate::credentials::{self, Wanted};
use crate::output::{self, Form};
use crate::path::Segment;
use crate::problem::Problem;
use crate::profile::Target;
use crate::question::{Consent, Detail, Question, title};
use crate::readers::{Readers, WHAT};
use crate::tree::{asks_first, is_in_workspace};
use crate::value::Json;
use crate::{done_before, leftover, workspace};

pub(crate) async fn run(
    catalog: &Catalog,
    operation: &Operation,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let mut given = Given::new(catalog, operation, matches)?;
    let schemas = catalog.schemas();
    let mut draft = Draft::new(catalog, operation, matches)?;
    let mut readers = Readers::of(schemas, operation, matches, &mut draft);
    let target = Target::find(matches)?;
    let consent = if asks_first(operation) {
        Consent::needed(matches)?
    } else {
        Consent::Given
    };
    let wanted = Wanted::by(operation);
    let credential = credentials::find(&target, wanted)?;
    let client = Client::new(target.server.clone(), credential.clone(), catalog)?;
    if is_in_workspace(operation) {
        let id = workspace::id(&client, &target, credential.as_ref()).await?;
        given.path.push((WORKSPACE, id));
    }
    if consent == Consent::Asked {
        let details = draft.details(schemas, &operation.body);
        let what = &operation.summary;
        agreed((operation, what), &given, &target, &client, details).await?;
    }
    let mut body = draft.complete()?;
    let list = List::of(operation);
    let after = Aftermath::of(catalog, operation, &given.path);
    loop {
        let query: Vec<_> = given
            .query
            .iter()
            .map(|(name, it)| (*name, it.as_str()))
            .collect();
        let delivered = client.call(operation, &given.path, &query, body.clone().into());
        let delivered = delivered.await;
        let refused = delivered.as_ref().err();
        if let Some(yes) = refused.and_then(|error| readers.asked(error)) {
            let details = yes.details(schemas, &operation.body);
            agreed((operation, WHAT), &given, &target, &client, details).await?;
            body = yes.complete()?;
            continue;
        }
        let delivered = delivered.map_err(|error| after.unanswered(error))?;
        let (json, headers) = match delivered {
            Delivered::Answered(answer) => answer,
            Delivered::DoneBefore(refusal) => {
                return done_before::tell(refusal, Some((schemas, operation)), form, &after);
            }
        };
        let settled = leftover::settle(&client, &target, wanted, &headers).await;
        let Some(json) = json else {
            return settled;
        };
        let Some(list) = &list else {
            let written = form.answer(&json);
            written.map_err(|problem| after.unwritten(problem))?;
            return settled;
        };
        let next = list.write(form, &json)?;
        settled?;
        let Some(next) = next else {
            return Ok(());
        };
        if !list.wants_all(matches) {
            output::note(&list.more(&next));
            return Ok(());
        }
        given.go_on(AFTER, next)?;
    }
}

/// What stands in the address.
struct Given<'a> {
    path: Vec<(&'a str, Segment)>,
    query: Vec<(&'a str, String)>,
    /// Which parts of a long list were asked for.
    parts: HashSet<String>,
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
            parts: HashSet::new(),
        };
        for parameter in operation
            .parameters
            .iter()
            .filter(|it| it.name != WORKSPACE)
        {
            let name = parameter.name.as_str();
            match (value(parameter, matches)?, parameter.place) {
                (Some(value), Place::Path) => given.path.push((name, Segment::new(&value)?)),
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
        // Following it would never end.
        if !self.parts.insert(next.clone()) {
            return Err(Problem::Other(
                "the server sent the same part twice, so this stops here".to_owned(),
            ));
        }
        self.query.retain(|(name, _)| *name != parameter);
        self.query.push((parameter, next));
        Ok(())
    }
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

/// Asks whether to do it, and fails if the answer is no. `what` is about to happen, in a sentence.
async fn agreed(
    (operation, what): (&Operation, &str),
    given: &Given<'_>,
    target: &Target,
    client: &Client<'_>,
    body: impl IntoIterator<Item = Detail>,
) -> Result<(), Problem> {
    let title = title(client, &given.path).await;
    let details = title.into_iter().chain(body).collect();
    question((operation, what), given, target, details).agreed()
}

fn question<'a>(
    (operation, what): (&'a Operation, &'a str),
    given: &Given<'_>,
    target: &Target,
    body: Vec<Detail>,
) -> Question<'a> {
    let mut words = vec!["ztl", operation.group.as_str(), &operation.verb];
    let path = given.path.iter().filter(|(name, _)| *name != WORKSPACE);
    words.extend(path.map(|(_, value)| value.as_str()));
    let query = given.query.iter();
    let query = query.map(|(name, value)| ((*name).to_owned(), value.clone()));
    Question {
        what,
        how: words.join(" "),
        place: match &target.workspace {
            Some(workspace) if is_in_workspace(operation) => {
                format!("{} in the workspace {workspace}", target.server)
            }
            Some(_) | None => target.server.to_string(),
        },
        details: query.chain(body).collect(),
    }
}

/// An answer that is a list, and whether there can be more of it.
struct List(Parts);

impl List {
    fn of(operation: &Operation) -> Option<Self> {
        match &operation.answer {
            Answer::Json(Shape::List { parts, .. }) => Some(Self(*parts)),
            Answer::Json(Shape::One(_))
            | Answer::Nothing
            | Answer::Bytes(_)
            | Answer::Events(_)
            | Answer::Socket
            | Answer::Redirect => None,
        }
    }

    /// Whether to go on by itself to the end of the list. `false` where the command does not have the flag for it.
    fn wants_all(&self, matches: &ArgMatches) -> bool {
        match self.0 {
            Parts::ByQuery => matches.get_flag(ALL),
            Parts::Whole | Parts::ByBody => false,
        }
    }

    /// What to say of a list that goes on, to somebody who wanted one part.
    fn more(&self, next: &str) -> String {
        let go_on = format!("There is more: add {} {next}", flag(AFTER));
        match self.0 {
            Parts::ByQuery => format!("{go_on}, or --all for everything"),
            Parts::Whole | Parts::ByBody => go_on,
        }
    }

    /// Writes the part, and says what to ask for to get the next one.
    fn write(&self, form: Form, json: &str) -> Result<Option<String>, Problem> {
        let mut value: Json = match (serde_json::from_str(json), self.0) {
            (Ok(value), _) => value,
            // Too deep to be read as a table. It is all there is.
            (Err(_), Parts::Whole) => {
                form.answer(json)?;
                return Ok(None);
            }
            (Err(error), Parts::ByQuery | Parts::ByBody) => {
                return Err(Problem::Other(format!(
                    "the answer cannot be read: {error}"
                )));
            }
        };
        let next = value.take(NEXT);
        match form {
            Form::Json => form.answer(json)?,
            Form::Text => {
                let items = value.take(ITEMS);
                // What else is in the answer, besides the list. An older server has the list in another place, so
                // this is all of its answer.
                output::text(&value)?;
                if let Some(items) = items {
                    output::text(&items)?;
                }
            }
        }
        Ok(match next {
            Some(Json::Text(next) | Json::Plain(next)) => Some(next),
            Some(Json::Null | Json::List(_) | Json::Object(_)) | None => None,
        })
    }
}
