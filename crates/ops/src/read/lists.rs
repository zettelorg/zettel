//! Which answers are lists. All of them have one shape, so that whoever can read one can read every one.

use crate::operation::{
    AFTER, Answer, Body, ITEMS, LIMIT, NEXT, Named, Parameter, Parts, Place, Shape,
};
use crate::problem::Broken;
use crate::schema::{Field, Kind, Schemas};

/// Finds the answers that are lists, and holds them to the one shape: whatever has [`ITEMS`] or a [`NEXT`] has both,
/// and is asked for its next part in the one way that there is.
pub(super) fn list(
    answer: Answer,
    (parameters, body): (&[Parameter], &Body),
    schemas: &Schemas,
) -> Result<Answer, Broken> {
    let asked = Asked::of(parameters, body, schemas);
    if asked.query.iter().any(|it| it.name == "before") {
        return Err(Broken::Before);
    }
    let Answer::Json(Shape::One(whole)) = answer else {
        return Ok(answer);
    };
    let fields = schemas.fields(&whole).map(|fields| fields.all);
    let fields = fields.unwrap_or_default();
    let named = |name: &str| fields.iter().find(|field| field.name == name);
    let (items, next) = match (named(ITEMS), named(NEXT)) {
        (None, None) => return Ok(Answer::Json(Shape::One(whole))),
        (Some(items), Some(next)) => (items, next),
        (Some(_), None) | (None, Some(_)) => return Err(Broken::List),
    };
    if !matches!(items.kind, Kind::List(_)) {
        return Err(Broken::List);
    }
    let parts = asked.parts(next, schemas)?;
    Ok(Answer::Json(Shape::List { whole, parts }))
}

/// What can be asked for, in the query and in the body.
struct Asked<'a> {
    query: Vec<&'a Parameter>,
    body: Vec<Field>,
}

impl<'a> Asked<'a> {
    fn of(parameters: &'a [Parameter], body: &Body, schemas: &Schemas) -> Self {
        let body = match body {
            Body::Json(body) => schemas.fields(body),
            Body::None | Body::Bytes => None,
        };
        let query = parameters.iter().filter(|it| it.place == Place::Query);
        Self {
            query: query.collect(),
            body: body.map(|fields| fields.all).unwrap_or_default(),
        }
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        let query = self.query.iter().map(|it| it.name.as_str());
        query.chain(self.body.iter().map(|it| it.name.as_str()))
    }

    /// How the part is asked for that `next` leads to.
    fn parts(&self, next: &Field, schemas: &Schemas) -> Result<Parts, Broken> {
        let is_asked = |name: &str| self.names().any(|it| it == name);
        if next.of.as_ref().is_some_and(|of| schemas.is_nothing(of)) {
            let is_whole = !is_asked(AFTER) && !is_asked(LIMIT);
            return is_whole.then_some(Parts::Whole).ok_or(Broken::WholeList);
        }
        let in_query = |name: &str, kind: &Kind| {
            let parameter = self.query.iter().find(|it| it.name == name);
            parameter.is_some_and(|it| match &it.value {
                Named::One(schema) => !it.required && schemas.kind(schema) == *kind,
                Named::List(_) => false,
            })
        };
        if in_query(AFTER, &next.kind) && in_query(LIMIT, &Kind::Integer) {
            return Ok(Parts::ByQuery);
        }
        let in_body = |name: &str| self.body.iter().find(|field| field.name == name);
        let goes_on =
            in_body(AFTER).is_some_and(|after| (&after.of, &after.kind) == (&next.of, &next.kind));
        let is_limited = in_body(LIMIT).is_some_and(|limit| limit.kind == Kind::Integer);
        if goes_on && is_limited {
            return Ok(Parts::ByBody);
        }
        Err(Broken::Next)
    }
}

#[cfg(test)]
#[path = "lists_tests.rs"]
mod tests;
