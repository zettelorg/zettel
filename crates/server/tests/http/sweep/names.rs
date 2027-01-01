//! What a request may be called. Every route refuses a name that the document does not have, in its query (but for
//! [`described::takes_any_query`]) and at any depth of its body, and takes a field that may be left out as `null` as well.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Map, Value};
use zettel_api::{ApiErrorBody, ApiErrorCode};
use zettel_ops::{Answer as Documented, Body, Operation};

use super::world::Credential;
use super::{SUCCEEDS_ELSEWHERE, Sweep};
use crate::described;

/// What no route takes.
const STRANGE: &str = "no_such_name";

/// The case, but with one more name than its route has.
pub(super) async fn check(sweep: &Sweep<'_>, caller: &Credential) -> Result<()> {
    let Some(operation) = sweep.promise.operation else {
        return Ok(());
    };
    let (query, body) = ((sweep.case.query)(&sweep.world), sweep.body());
    // Another server sends a browser there, with whatever that one chose.
    if operation.answer != Documented::Redirect {
        let mark = if query.is_empty() { '?' } else { '&' };
        let strange = format!("{query}{mark}{STRANGE}=1");
        if described::takes_any_query(operation) {
            let call = sweep.call_with(&sweep.app, &sweep.params(), (&strange, body.clone()))?;
            let answer = caller.add_to(call).send().await?;
            ensure!(answer.status == sweep.case.success, "{strange}: {answer:?}");
        } else {
            is_refused(sweep, caller, (&strange, body.clone())).await?;
        }
    }
    // Those are refused for another reason first.
    if !matches!(operation.body, Body::Json(_)) || SUCCEEDS_ELSEWHERE.contains(&sweep.case.op) {
        return Ok(());
    }
    let mut at_the_top = body.clone();
    at_the_top[STRANGE] = 1.into();
    is_refused(sweep, caller, (&query, at_the_top)).await?;
    let mut inside = body;
    if let Some(object) = last_object_in(&mut inside) {
        object.insert(STRANGE.to_owned(), 1.into());
    }
    // In a map of values it is a name like any other: that nothing is called so is found out where the properties are known.
    let is_strange = match &operation.body {
        Body::Json(schema) => described::catalog()?
            .schemas()
            .unknown_name(schema, &inside),
        Body::None | Body::Bytes => None,
    };
    if is_strange.is_some() {
        is_refused(sweep, caller, (&query, inside)).await?;
    }
    Ok(())
}

async fn is_refused(
    sweep: &Sweep<'_>,
    caller: &Credential,
    (query, body): (&str, Value),
) -> Result<()> {
    let call = sweep.call_with(&sweep.app, &sweep.params(), (query, body))?;
    let answer = caller.add_to(call).send().await?;
    let refused: ApiErrorBody = serde_json::from_slice(&answer.body)
        .with_context(|| format!("{STRANGE} is taken: {answer:?}"))?;
    let field = refused.field.as_deref().unwrap_or_default();
    ensure!(
        refused.code == ApiErrorCode::BadRequest && field.ends_with(STRANGE),
        "{STRANGE} is not what is refused: {refused:?}"
    );
    // Whoever reads it knows what to write instead.
    ensure!(
        refused.message.contains("There are ") || refused.message.contains("There is nothing"),
        "{refused:?}"
    );
    Ok(())
}

/// The last object that is somewhere in this one, as deep as it goes. `None` if there is none.
fn last_object_in(json: &mut Value) -> Option<&mut Map<String, Value>> {
    let inside: Vec<&mut Value> = match json {
        Value::Object(fields) => fields.values_mut().collect(),
        Value::Array(items) => items.iter_mut().collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return None,
    };
    let found = inside.into_iter().rev().find(|it| has_object(it))?;
    if found.is_object() && !has_object_inside(found) {
        return found.as_object_mut();
    }
    last_object_in(found)
}

fn has_object(json: &Value) -> bool {
    json.is_object() || has_object_inside(json)
}

fn has_object_inside(json: &Value) -> bool {
    match json {
        Value::Object(fields) => fields.values().any(has_object),
        Value::Array(items) => items.iter().any(has_object),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

/// `body` with `null` for every field that it leaves out and may leave out, also for what only another variant of it has.
/// Many programs send it so.
pub(super) fn with_nulls(operation: &Operation, mut body: Value) -> Result<Value> {
    let (Body::Json(schema), Some(sent)) = (&operation.body, body.as_object_mut()) else {
        return Ok(body);
    };
    let written = described::catalog()?.schemas().written_out(schema);
    let mut open = vec![&written.schema];
    while let Some(schema) = open.pop() {
        if let Some(name) = schema["$ref"].as_str() {
            let name = name.trim_start_matches("#/$defs/");
            open.extend(written.defs.get(name));
        }
        open.extend(schema["oneOf"].as_array().into_iter().flatten());
        for (name, _) in schema["properties"].as_object().into_iter().flatten() {
            sent.entry(name.clone()).or_insert(Value::Null);
        }
    }
    Ok(body)
}
