//! What a route takes and answers with.

use std::collections::BTreeMap;

use utoipa::openapi::path::{self, ParameterIn, ParameterStyle};
use utoipa::openapi::schema::{ArrayItems, SchemaType, Type};
use utoipa::openapi::{Content, RefOr, Required, Response, Schema};

use crate::operation::{Answer, Body, Extent, Named, Parameter, PathTemplate, Place, Shape};
use crate::problem::Broken;
use crate::schema::{Kind, Schemas};

/// What is sent, in one of the two ways there are.
enum Sent {
    Json(Named),
    Bytes,
}

const BYTES: &str = "application/octet-stream";

/// The status of a range of bytes, which is no answer of its own.
const RANGE: &str = "206";

pub(super) fn answer(operation: &path::Operation, schemas: &Schemas) -> Result<Answer, Broken> {
    let all = &operation.responses.responses;
    let mut successes =
        (all.iter()).filter(|(status, _)| status.starts_with('2') && *status != RANGE);
    let answer = match (successes.next(), successes.next()) {
        (Some((one, _)), Some((other, _))) => {
            return Err(Broken::TwoAnswers(one.clone(), other.clone()));
        }
        (Some((status, response)), None) => success(status, response, schemas)?,
        (None, _) if all.contains_key(RANGE) => return Err(Broken::Range),
        (None, _) if all.contains_key("101") => Answer::Socket,
        (None, _) if all.keys().any(|status| status.starts_with('3')) => Answer::Redirect,
        (None, _) => return Err(Broken::NoAnswer),
    };
    match all.get(RANGE) {
        None => Ok(answer),
        Some(range) if is_range(&answer, range) => Ok(Answer::Bytes(Extent::WholeOrRange)),
        Some(_) => Err(Broken::Range),
    }
}

fn is_range(answer: &Answer, range: &RefOr<Response>) -> bool {
    let RefOr::T(range) = range else {
        return false;
    };
    let mut kinds = range.content.keys();
    *answer == Answer::Bytes(Extent::Whole)
        && kinds.next().is_some_and(|it| it == BYTES)
        && kinds.next().is_none()
}

fn success(status: &str, response: &RefOr<Response>, schemas: &Schemas) -> Result<Answer, Broken> {
    let RefOr::T(response) = response else {
        return Err(Broken::Reference(status.to_owned()));
    };
    if status == "204" {
        let is_empty = response.content.is_empty();
        return is_empty.then_some(Answer::Nothing).ok_or(Broken::BodyIn204);
    }
    Ok(match sent(status, response.content.iter(), schemas)? {
        Sent::Json(Named::One(schema)) => Answer::Json(Shape::One(schema)),
        Sent::Json(Named::List(schema)) => Answer::Json(Shape::List(schema)),
        Sent::Bytes => Answer::Bytes(Extent::Whole),
    })
}

/// An object with one list and a `next`, on a route with a parameter to go on with, is a part of a
/// longer list.
pub(super) fn in_parts(answer: Answer, parameters: &[Parameter], schemas: &Schemas) -> Answer {
    let part = match &answer {
        Answer::Json(Shape::One(whole)) => {
            let fields = schemas.fields(whole).unwrap_or_default();
            let mut lists = fields
                .iter()
                .filter(|field| matches!(field.kind, Kind::List(_)));
            let list = lists.next().filter(|_| lists.next().is_none());
            let next = fields.iter().find(|field| field.name == "next");
            let parameter = parameters.iter().find(|parameter| {
                parameter.place == Place::Query
                    && matches!(parameter.name.as_str(), "before" | "after")
            });
            list.zip(next)
                .zip(parameter)
                .map(|((list, next), parameter)| Shape::Part {
                    whole: whole.clone(),
                    items: list.name.clone(),
                    next: next.name.clone(),
                    parameter: parameter.name.clone(),
                })
        }
        Answer::Json(Shape::List(_) | Shape::Part { .. })
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Socket
        | Answer::Redirect => None,
    };
    part.map_or(answer, Answer::Json)
}

pub(super) fn body(operation: &path::Operation, schemas: &Schemas) -> Result<Body, Broken> {
    let place = "the body";
    let Some(body) = &operation.request_body else {
        return Ok(Body::None);
    };
    let RefOr::T(body) = body else {
        return Err(Broken::Reference(place.to_owned()));
    };
    if body.required != Some(Required::True) {
        return Err(Broken::OptionalBody);
    }
    match sent(place, body.content.iter(), schemas)? {
        Sent::Json(Named::One(schema)) => Ok(Body::Json(schema)),
        Sent::Json(Named::List(_)) => Err(Broken::Nameless(place.to_owned())),
        Sent::Bytes => Ok(Body::Bytes),
    }
}

fn sent<'a>(
    place: &str,
    contents: impl Iterator<Item = (&'a String, &'a RefOr<Content>)>,
    schemas: &Schemas,
) -> Result<Sent, Broken> {
    let contents: Vec<_> = contents.collect();
    match contents.as_slice() {
        [(kind, RefOr::T(content))] if *kind == "application/json" => {
            named(place, content.schema.as_ref(), schemas).map(Sent::Json)
        }
        [(kind, _)] if *kind == BYTES => Ok(Sent::Bytes),
        _ => Err(Broken::Content(place.to_owned())),
    }
}

/// Those of the path in its order, then those of the query as documented.
pub(super) fn parameters<'a>(
    path: &PathTemplate,
    documented: impl Iterator<Item = &'a RefOr<path::Parameter>>,
    schemas: &Schemas,
    broken: &mut Vec<Broken>,
) -> Vec<Parameter> {
    let mut in_path = BTreeMap::new();
    let mut in_query = Vec::new();
    for documented in documented {
        match parameter(documented, schemas) {
            Ok(parameter) if parameter.place == Place::Path => {
                in_path.insert(parameter.name.clone(), parameter);
            }
            Ok(parameter) => in_query.push(parameter),
            Err(problem) => broken.push(problem),
        }
    }
    let mut found = Vec::new();
    for name in path.placeholders() {
        match in_path.remove(name) {
            Some(parameter) => found.push(parameter),
            None => broken.push(Broken::Undocumented(name.to_owned())),
        }
    }
    broken.extend(in_path.into_keys().map(Broken::NotInPath));
    found.extend(in_query);
    found
}

fn parameter(parameter: &RefOr<path::Parameter>, schemas: &Schemas) -> Result<Parameter, Broken> {
    let RefOr::T(parameter) = parameter else {
        return Err(Broken::Reference("a parameter".to_owned()));
    };
    let name = &parameter.name;
    let place = match parameter.parameter_in {
        ParameterIn::Path => Place::Path,
        ParameterIn::Query => Place::Query,
        ParameterIn::Header | ParameterIn::Cookie | ParameterIn::QueryString => {
            return Err(Broken::ParameterPlace(name.clone()));
        }
    };
    let value = named(name, parameter.schema.as_ref(), schemas)?;
    let has_commas = place == Place::Query
        && parameter.explode == Some(false)
        && matches!(parameter.style, None | Some(ParameterStyle::Form));
    if matches!(value, Named::List(_)) && !has_commas {
        return Err(Broken::ListStyle(name.clone()));
    }
    Ok(Parameter {
        name: name.clone(),
        place,
        required: parameter.required == Required::True,
        description: parameter.description.clone().unwrap_or_default(),
        value,
    })
}

/// One of the types of the document, or a list of them.
fn named(place: &str, schema: Option<&RefOr<Schema>>, schemas: &Schemas) -> Result<Named, Broken> {
    let one = |schema: &RefOr<Schema>| match schema {
        RefOr::Ref(reference) => {
            let location = &reference.ref_location;
            schemas.at(location).ok_or_else(|| Broken::UnknownSchema {
                place: place.to_owned(),
                location: location.clone(),
            })
        }
        RefOr::T(_) => Err(Broken::Nameless(place.to_owned())),
    };
    match schema {
        Some(RefOr::T(Schema::Array(array)))
            if array.schema_type == SchemaType::Type(Type::Array) =>
        {
            match &array.items {
                ArrayItems::RefOrSchema(items) => one(items).map(Named::List),
                ArrayItems::False => Err(Broken::Nameless(place.to_owned())),
            }
        }
        Some(schema) => one(schema).map(Named::One),
        None => Err(Broken::Nameless(place.to_owned())),
    }
}
