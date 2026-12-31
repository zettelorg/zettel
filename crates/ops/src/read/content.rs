//! What a route takes and answers with.

use std::collections::{BTreeMap, BTreeSet};

use utoipa::Number;
use utoipa::openapi::path::{self, ParameterIn, ParameterStyle};
use utoipa::openapi::schema::{ArrayItems, SchemaType, Type};
use utoipa::openapi::{Content, Deprecated, RefOr, Required, Response, Schema};

use crate::operation::{
    Answer, Body, Bytes, Extent, Media, Named, Parameter, PathTemplate, Place, Shape,
};
use crate::problem::Broken;
use crate::rules;
use crate::schema::{SchemaRef, Schemas};

/// What is sent, in one of the ways there are.
enum Sent {
    Json(Named),
    Bytes(Media),
    /// Each of this type.
    Events(SchemaRef),
}

const JSON: &str = "application/json";
const EVENTS: &str = "text/event-stream";

/// The status of a range of bytes, which is no answer of its own.
const RANGE: &str = "206";
/// "What you have is still right". It goes with any answer.
const NOT_MODIFIED: &str = "304";

/// The successful answer, with its status.
pub(super) fn answer(
    operation: &path::Operation,
    schemas: &Schemas,
) -> Result<(u16, Answer), Broken> {
    let all = &operation.responses.responses;
    let successes = all.iter().filter(|(status, _)| {
        status.starts_with(['1', '2', '3']) && ![RANGE, NOT_MODIFIED].contains(&status.as_str())
    });
    let (status, response) = match successes.collect::<Vec<_>>().as_slice() {
        [only] => *only,
        [(one, _), (other, _), ..] => {
            return Err(Broken::TwoAnswers((*one).clone(), (*other).clone()));
        }
        [] if all.contains_key(RANGE) => return Err(Broken::Range),
        [] => return Err(Broken::NoAnswer),
    };
    let code = status.parse().ok().ok_or(Broken::NoAnswer)?;
    let answer = match code {
        101 => Answer::Socket,
        200..=299 => success(status, response, schemas)?,
        300..=399 => Answer::Redirect,
        _ => return Err(Broken::NoAnswer),
    };
    match (all.get(RANGE), answer) {
        (None, answer) => Ok((code, answer)),
        (Some(range), Answer::Bytes(whole)) if is_range_of(whole, range) => {
            let extent = Extent::WholeOrRange;
            Ok((code, Answer::Bytes(Bytes { extent, ..whole })))
        }
        (Some(_), _) => Err(Broken::Range),
    }
}

pub(super) fn refusals(operation: &path::Operation) -> BTreeSet<u16> {
    let statuses = operation.responses.responses.keys();
    let statuses = statuses.filter_map(|status| status.parse().ok());
    statuses
        .filter(|status| (400..=599).contains(status))
        .collect()
}

/// A file can be had in parts. An archive is made while it is sent, so there is no part of it to ask for.
fn is_range_of(whole: Bytes, range: &RefOr<Response>) -> bool {
    let RefOr::T(range) = range else {
        return false;
    };
    let mut kinds = range.content.keys().map(|kind| Media::read(kind));
    whole == FILE && kinds.next() == Some(Some(FILE.media)) && kinds.next().is_none()
}

/// All of a file.
const FILE: Bytes = Bytes {
    media: Media::File,
    extent: Extent::Whole,
};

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
        Sent::Json(Named::List(_)) => return Err(Broken::BareList),
        Sent::Bytes(media) => Answer::Bytes(Bytes { media, ..FILE }),
        Sent::Events(event) => Answer::Events(event),
    })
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
        Sent::Bytes(Media::File) => Ok(Body::Bytes),
        // What `application/octet-stream` means for a body is the business of the layers: no other kind has it.
        Sent::Bytes(Media::Zip | Media::Csv) | Sent::Events(_) => {
            Err(Broken::Content(place.to_owned()))
        }
    }
}

fn sent<'a>(
    place: &str,
    contents: impl Iterator<Item = (&'a String, &'a RefOr<Content>)>,
    schemas: &Schemas,
) -> Result<Sent, Broken> {
    let contents: Vec<_> = contents.collect();
    match contents.as_slice() {
        [(kind, RefOr::T(content))] if *kind == JSON => {
            named(place, content.schema.as_ref(), schemas).map(Sent::Json)
        }
        [(kind, RefOr::T(content))] if *kind == EVENTS => events(place, content, schemas),
        // The one place that says which bytes there are: [`Media`].
        [(kind, _)] => {
            let media = Media::read(kind).ok_or_else(|| Broken::Content(place.to_owned()))?;
            Ok(Sent::Bytes(media))
        }
        _ => Err(Broken::Content(place.to_owned())),
    }
}

/// The schema of the whole would be that of an endless text, so it says nothing here.
fn events(place: &str, content: &Content, schemas: &Schemas) -> Result<Sent, Broken> {
    if content.schema.is_some() || content.item_schema.is_none() {
        return Err(Broken::Events);
    }
    match named(place, content.item_schema.as_ref(), schemas)? {
        Named::One(event) => Ok(Sent::Events(event)),
        Named::List(_) => Err(Broken::Events),
    }
}

/// Those of the path in its order, then those of the query as documented. A header that may be left out is for
/// whatever is around the routes, and no parameter of one.
pub(super) fn parameters<'a>(
    path: &PathTemplate,
    documented: impl Iterator<Item = &'a RefOr<path::Parameter>>,
    schemas: &Schemas,
    broken: &mut Vec<Broken>,
) -> Vec<Parameter> {
    let mut in_path = BTreeMap::new();
    let mut in_query = Vec::new();
    for documented in documented.filter(|it| !is_optional_header(it)) {
        let read = parameter(documented, schemas);
        broken.extend(read.as_ref().ok().and_then(rules::id_type));
        match read {
            Ok(parameter) if parameter.place == Place::Path => {
                let before = in_path.insert(parameter.name.clone(), parameter);
                broken.extend(before.map(|it| Broken::Twice(it.name)));
            }
            Ok(parameter) => {
                if in_query
                    .iter()
                    .any(|it: &Parameter| it.name == parameter.name)
                {
                    broken.push(Broken::Twice(parameter.name.clone()));
                }
                in_query.push(parameter);
            }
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

fn is_optional_header(parameter: &RefOr<path::Parameter>) -> bool {
    match parameter {
        RefOr::T(it) => {
            matches!(it.parameter_in, ParameterIn::Header) && it.required != Required::True
        }
        RefOr::Ref(_) => false,
    }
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
    let (schema, most) = bounded(parameter.schema.as_ref());
    let value = named(name, schema, schemas)?;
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
        is_deprecated: parameter.deprecated == Some(Deprecated::True),
        value,
        most,
    })
}

/// A type that this place takes only up to a number: the type and an integer with a `maximum`, both in an `allOf`.
fn bounded(schema: Option<&RefOr<Schema>>) -> (Option<&RefOr<Schema>>, Option<u64>) {
    let Some(RefOr::T(Schema::AllOf(both))) = schema else {
        return (schema, None);
    };
    let [of, RefOr::T(Schema::Object(bound))] = both.items.as_slice() else {
        return (schema, None);
    };
    let most = match bound.maximum {
        Some(Number::Int(most)) => u64::try_from(most).ok(),
        Some(Number::UInt(most)) => u64::try_from(most).ok(),
        Some(Number::Float(_)) | None => None,
    };
    // Whatever else is said in this way has no name, and is refused for that.
    most.map_or((schema, None), |most| (Some(of), Some(most)))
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

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
