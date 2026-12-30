//! The arguments of a tool: what its schema says about them, and how they become a request.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Bytes;
use serde_json::{Map, Value, json};
use url::form_urlencoded;
use uuid::Uuid;
use zettel_ops::{
    Asked, Body, Kind, Method, Named, Need, Operation, Parameter as Described, Place, SchemaRef,
    Schemas,
};

use crate::JsonObject;
use crate::brief::shorten;
use crate::consent::{Consent, Question, is_asked};
use crate::excerpt::{self, CONTINUE};
use crate::failure::Failure;
use crate::file::{self, CONTENT, SHOW, Source, URL};

/// Comes from the token, and is never an argument.
const WORKSPACE: &str = "workspace_id";

/// The one argument for a body that is a union, whose variants cannot be put side by side.
const BODY: &str = "body";

/// Which version of a text the caller has read.
const EXPECTED: &str = "expected";

/// The type that says whether somebody is still typing. A program never is.
const TYPING: &str = "Typing";

/// Why a route cannot be a tool as it is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    #[error("two arguments would be called `{0}`")]
    SameName(String),
    #[error("the parameter `{0}` is neither an id, a word, a number nor text in the query")]
    Parameter(String),
    #[error("its body asks for consent to a change of access somewhere below its own fields")]
    HiddenConsent,
}

/// The arguments of one tool.
#[derive(Debug, Clone)]
pub(crate) struct Input {
    pub(crate) schema: Arc<JsonObject>,
    parameters: Vec<Parameter>,
    body: Shape,
    question: Option<Question>,
    /// When the body has to say which version it replaces.
    expected: Option<Asked>,
}

#[derive(Debug, Clone)]
struct Parameter {
    name: String,
    place: Place,
    required: bool,
    kind: Kind,
}

#[derive(Debug, Clone)]
enum Shape {
    None,
    /// Each of its fields is an argument.
    Fields,
    /// All of it is the argument `body`.
    Whole,
    /// It is a file, which is the argument `content`.
    File {
        /// The route that gets it from the argument `url` instead, if the API has one.
        by_address: Option<Box<Operation>>,
    },
}

/// What a request brings. It can be sent more than once, and is there once.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sent {
    Nothing,
    /// Written as JSON.
    Json(Bytes),
    File(Bytes),
}

/// A request to the API, without who sends it.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub(crate) method: Method,
    /// Made of what the document says, and of ids and words that were read as such.
    pub(crate) uri: String,
    pub(crate) body: Sent,
}

impl Input {
    /// The arguments for a route. `by_address` is the one that fetches a file, for the one that is sent it.
    pub(crate) fn of(
        operation: &Operation,
        by_address: Option<&Operation>,
        schemas: &Schemas,
    ) -> Result<Self, Fault> {
        let mut arguments = Arguments::default();
        let mut parameters = Vec::new();
        // Only a person can agree that anybody may read a page, so nobody else has to hear of the question.
        let ours = |it: &&Described| it.name != WORKSPACE && !for_a_person(it);
        for parameter in operation.parameters.iter().filter(ours) {
            let read = Parameter::read(parameter, schemas)?;
            // A file with an address has a name without being given one.
            let is_required = read.required && !(by_address.is_some() && read.name == file::NAME);
            arguments.add(&read.name, described(parameter, schemas), is_required)?;
            parameters.push(read);
        }
        if excerpt::list_in(operation).is_some() {
            arguments.add(CONTINUE, excerpt::argument(), false)?;
        }
        let mut input = Self {
            schema: Arc::default(),
            parameters,
            body: Shape::None,
            question: None,
            expected: None,
        };
        match &operation.body {
            Body::None => {}
            Body::Json(body) => input.take_body(body, schemas, &mut arguments)?,
            Body::Bytes => {
                let is_only_way = by_address.is_none();
                arguments.add(CONTENT, file::argument(), is_only_way)?;
                if let Some(Body::Json(body)) = by_address.map(|other| &other.body) {
                    let url = schemas.written_out(body).schema["properties"][URL].take();
                    arguments.add(URL, url, false)?;
                }
                input.body = Shape::File {
                    by_address: by_address.cloned().map(Box::new),
                };
            }
        }
        input.schema = Arc::new(arguments.into_schema());
        Ok(input)
    }

    fn take_body(
        &mut self,
        body: &SchemaRef,
        schemas: &Schemas,
        arguments: &mut Arguments,
    ) -> Result<(), Fault> {
        let fields = schemas.fields(body);
        self.question = fields.as_ref().and_then(Question::find);
        let mut reachable = schemas.reachable(body).into_iter();
        if self.question.is_none() && reachable.any(|it| Question::is_asked_by(it.name())) {
            return Err(Fault::HiddenConsent);
        }
        let mut all = fields.iter().flat_map(|fields| &fields.all);
        let expected = all.find(|it| it.name == EXPECTED && it.need == Need::ValueOrNull);
        self.expected = expected.map(|it| it.asked.clone());

        let mut written = schemas.written_out(body);
        if let Some(question) = &self.question {
            question.leave_out(&mut written.schema);
        }
        for field in fields.iter().flat_map(|fields| &fields.all) {
            if field.of.as_ref().is_some_and(|of| of.name() == TYPING) {
                leave_out(&field.name, &mut written.schema);
            }
        }
        // Whether `serde_json` keeps the order of fields depends on what else is built with it, and then a field
        // that is taken out leaves its place to the last one. The list of what is required follows that order.
        written.schema.sort_all_objects();
        arguments.defs.extend(written.defs);
        let Some(properties) = written.schema["properties"].as_object() else {
            self.body = Shape::Whole;
            return arguments.add(BODY, written.schema, true);
        };
        let required = |name: &str| {
            let names = written.schema["required"].as_array();
            names.is_some_and(|names| names.iter().any(|it| it == name))
        };
        for (name, schema) in properties {
            arguments.add(name, schema.clone(), required(name))?;
        }
        self.body = Shape::Fields;
        Ok(())
    }

    pub(crate) fn takes_a_file(&self) -> bool {
        matches!(self.body, Shape::File { .. })
    }

    pub(crate) fn asks_for_consent(&self) -> bool {
        self.question.is_some()
    }

    /// Puts the arguments where the route wants them. They are what the schema says, and what is not for the
    /// route has been taken out: see `Tool::run`.
    pub(crate) fn call(
        &self,
        operation: &Operation,
        mut arguments: JsonObject,
        workspace: Uuid,
        consent: Consent,
    ) -> Result<Call, Failure> {
        if let Shape::File { by_address } = &self.body {
            let routes = (operation, by_address.as_deref());
            return self.file_call(routes, arguments, workspace);
        }
        Ok(Call {
            method: operation.method,
            uri: self.uri(operation, &mut arguments, workspace)?,
            body: self.body(arguments, consent)?,
        })
    }

    /// The call for a file: to the route that is sent it, or to the other one, whose body has what is in the query of the
    /// first. A model that puts a file on a page wants it to be seen, so it has to say if not.
    fn file_call(
        &self,
        (sent, by_address): (&Operation, Option<&Operation>),
        mut arguments: JsonObject,
        workspace: Uuid,
    ) -> Result<Call, Failure> {
        let shows = self.parameters.iter().any(|it| it.name == SHOW);
        if shows && arguments.get(SHOW).is_none_or(Value::is_null) {
            arguments.insert(SHOW.to_owned(), true.into());
        }
        match (file::source(&mut arguments)?, by_address) {
            (Source::Address(url), Some(fetches)) => {
                let uri = self.path(fetches, &mut arguments, workspace)?;
                arguments.insert(URL.to_owned(), url);
                // The route has a type for each that says no `null`.
                arguments.retain(|_, value| !value.is_null());
                Ok(Call {
                    method: fetches.method,
                    uri,
                    body: Sent::Json(Value::Object(arguments).to_string().into()),
                })
            }
            // The definition has no `url` then, so nobody gets here with one.
            (Source::Address(_), None) => Err(Failure::internal()),
            (Source::Content(file), _) => Ok(Call {
                method: sent.method,
                uri: self.uri(sent, &mut arguments, workspace)?,
                body: Sent::File(file.into()),
            }),
        }
    }

    /// The path of a route with the arguments that belong there, which are taken out.
    fn path(
        &self,
        operation: &Operation,
        arguments: &mut JsonObject,
        workspace: Uuid,
    ) -> Result<String, Failure> {
        let mut path = operation
            .path
            .as_str()
            .replace("{workspace_id}", &workspace.to_string());
        for parameter in self.parameters.iter().filter(|it| it.place == Place::Path) {
            let given = arguments.remove(&parameter.name);
            if let Some(text) = parameter.text(given)? {
                path = path.replace(&format!("{{{}}}", parameter.name), &text);
            }
        }
        Ok(path)
    }

    /// The same with the query.
    fn uri(
        &self,
        operation: &Operation,
        arguments: &mut JsonObject,
        workspace: Uuid,
    ) -> Result<String, Failure> {
        let path = self.path(operation, arguments, workspace)?;
        let mut query = form_urlencoded::Serializer::new(String::new());
        for parameter in self.parameters.iter().filter(|it| it.place == Place::Query) {
            let given = arguments.remove(&parameter.name);
            if let Some(text) = parameter.text(given)? {
                query.append_pair(&parameter.name, &text);
            }
        }
        let query = query.finish();
        Ok(if query.is_empty() {
            path
        } else {
            format!("{path}?{query}")
        })
    }

    fn body(&self, mut arguments: JsonObject, consent: Consent) -> Result<Sent, Failure> {
        let mut body = match self.body {
            // A file has a call of its own: see above.
            Shape::None | Shape::File { .. } => return Ok(Sent::Nothing),
            Shape::Fields => arguments,
            Shape::Whole => match arguments.remove(BODY) {
                Some(Value::Object(body)) => body,
                Some(_) | None => {
                    return Err(Failure::bad_request("`body` has to be an object", BODY));
                }
            },
        };
        self.replaces_only_what_was_read(&body)?;
        if let Some(question) = &self.question {
            question.answer(consent, &mut body);
        }
        Ok(Sent::Json(Value::Object(body).to_string().into()))
    }

    /// The API lets a caller replace a text without having seen it. A model must not: it would undo what
    /// somebody else has just written, and not know.
    fn replaces_only_what_was_read(&self, body: &Map<String, Value>) -> Result<(), Failure> {
        let is_missing = body.get(EXPECTED).is_none_or(Value::is_null);
        let is_asked = (self.expected.as_ref()).is_some_and(|asked| is_asked(asked, body));
        if is_asked && is_missing {
            let message = "`expected` has to say which version this replaces: read the page first, and \
                           send the version that came with it";
            return Err(Failure::bad_request(message, EXPECTED));
        }
        Ok(())
    }
}

/// Takes a field that nobody has to send out of the schema of a body.
fn leave_out(field: &str, schema: &mut Value) {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        properties.remove(field);
    }
}

/// The schema of a tool while it is put together.
#[derive(Default)]
struct Arguments {
    properties: Map<String, Value>,
    required: Vec<String>,
    defs: BTreeMap<String, Value>,
}

impl Arguments {
    fn add(&mut self, name: &str, schema: Value, is_required: bool) -> Result<(), Fault> {
        if self.properties.insert(name.to_owned(), schema).is_some() {
            return Err(Fault::SameName(name.to_owned()));
        }
        if is_required {
            self.required.push(name.to_owned());
        }
        Ok(())
    }

    fn into_schema(self) -> JsonObject {
        let mut schema = json!({
            "type": "object",
            "properties": self.properties,
            "required": self.required,
            "additionalProperties": false,
        });
        if !self.defs.is_empty() {
            schema["$defs"] = self.defs.into_iter().collect();
        }
        // `shorten` goes by the order of fields, and leaves another one behind.
        schema.sort_all_objects();
        shorten(&mut schema);
        schema.sort_all_objects();
        // It is an object, as is to be seen above.
        schema
            .as_object_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

fn for_a_person(parameter: &Described) -> bool {
    match &parameter.value {
        Named::One(schema) | Named::List(schema) => schema.name() == "PublicConsent",
    }
}

/// The schema of a parameter: its type, and what is said about it at the route.
fn described(parameter: &Described, schemas: &Schemas) -> Value {
    let (one, is_list) = match &parameter.value {
        Named::One(schema) => (schema, false),
        Named::List(schema) => (schema, true),
    };
    // No parameter has a type that needs `$defs`: see `Parameter::read`.
    let mut schema = schemas.written_out(one).schema;
    if is_list {
        schema = json!({ "type": "array", "items": schema });
    }
    if !parameter.description.is_empty() {
        schema["description"] = parameter.description.as_str().into();
    }
    schema
}

impl Parameter {
    fn read(parameter: &Described, schemas: &Schemas) -> Result<Self, Fault> {
        let kind = match &parameter.value {
            Named::One(schema) => schemas.kind(schema),
            Named::List(schema) => Kind::List(Box::new(schemas.kind(schema))),
        };
        let fits = match (&kind, parameter.place) {
            // Text in a path could lead to another route.
            (Kind::Text, place) => place == Place::Query,
            // They are separated by commas, which a text could have in it.
            (Kind::List(items), place) => place == Place::Query && is_plain(items),
            (kind, _) => is_plain(kind),
        };
        if !fits {
            return Err(Fault::Parameter(parameter.name.clone()));
        }
        Ok(Self {
            name: parameter.name.clone(),
            place: parameter.place,
            required: parameter.required,
            kind,
        })
    }

    /// What goes into the address, or `None` for one that may be left out and is.
    fn text(&self, given: Option<Value>) -> Result<Option<String>, Failure> {
        let given = given.filter(|value| !value.is_null());
        let Some(given) = given else {
            if self.required {
                let message = format!("`{}` is missing", self.name);
                return Err(Failure::bad_request(message, &self.name));
            }
            return Ok(None);
        };
        let text = match (&self.kind, &given) {
            (Kind::List(kind), Value::Array(items)) => {
                let items = items.iter().map(|item| one(kind, item));
                items.collect::<Option<Vec<_>>>().map(|it| it.join(","))
            }
            (kind, value) => one(kind, value),
        };
        let Some(text) = text else {
            let message = format!("`{}` has to be {}", self.name, wanted(&self.kind));
            return Err(Failure::bad_request(message, &self.name));
        };
        Ok(Some(text))
    }
}

/// Whether a value of this kind is safe anywhere in an address.
fn is_plain(kind: &Kind) -> bool {
    match kind {
        Kind::Id(_) | Kind::Words(_) | Kind::Integer | Kind::Boolean => true,
        Kind::Text
        | Kind::Secret
        | Kind::Number
        | Kind::Fields(_)
        | Kind::List(_)
        | Kind::Json { .. } => false,
    }
}

/// One value as it goes into an address. An id is written anew from what was read, so nothing but an id gets
/// there.
fn one(kind: &Kind, value: &Value) -> Option<String> {
    match kind {
        Kind::Id(_) => Uuid::parse_str(value.as_str()?)
            .ok()
            .map(|id| id.to_string()),
        Kind::Words(words) => {
            let word = value.as_str()?;
            words.iter().any(|it| it == word).then(|| word.to_owned())
        }
        Kind::Integer => value.as_i64().map(|number| number.to_string()),
        Kind::Boolean => value.as_bool().map(|yes| yes.to_string()),
        Kind::Text => value.as_str().map(str::to_owned),
        Kind::Secret | Kind::Number | Kind::Fields(_) | Kind::List(_) | Kind::Json { .. } => None,
    }
}

fn wanted(kind: &Kind) -> String {
    match kind {
        Kind::Id(_) => "an id, a UUID".to_owned(),
        Kind::Words(words) => format!("one of {}", words.join(", ")),
        Kind::Integer => "a whole number".to_owned(),
        Kind::Boolean => "true or false".to_owned(),
        Kind::List(items) => format!("a list, and each item {}", wanted(items)),
        Kind::Text | Kind::Secret | Kind::Number | Kind::Fields(_) | Kind::Json { .. } => {
            "text".to_owned()
        }
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
