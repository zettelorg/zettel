//! What a program that was written for one document would miss in another: a route, a parameter, a field, a variant or a word
//! that is gone, a value of another type, and something that has to be sent now.
//!
//! It reads the JSON as it is and not through `Catalog`, whose rules the older document need not keep. An answer may gain
//! fields, variants and words, as the guide at `/api/docs` says, so none of that is a break. A name in a break is that of the
//! older document.

use std::collections::BTreeSet;

use serde_json::Value;

const METHODS: [&str; 5] = ["get", "put", "post", "patch", "delete"];

/// One line for each: `NewPage.parent: gone`.
pub(crate) fn between(old: &Value, new: &Value) -> BTreeSet<String> {
    let mut walk = Walk {
        old,
        new,
        seen: BTreeSet::new(),
        found: BTreeSet::new(),
    };
    for (path, item) in old["paths"].as_object().into_iter().flatten() {
        for method in METHODS {
            let (before, now) = (&item[method], &new["paths"][path.as_str()][method]);
            // Nobody can have used one that was not built.
            if before.is_object() && before["x-not-built"] != true {
                walk.route(before, now);
            }
        }
    }
    walk.found
}

/// Who sends a value. A program has to send what is wanted now, and finds in an answer what it knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Request,
    Answer,
}

struct Walk<'a> {
    old: &'a Value,
    new: &'a Value,
    /// The pairs of types that were compared, or are being compared: some contain themselves.
    seen: BTreeSet<(Option<&'a str>, Option<&'a str>, Way)>,
    found: BTreeSet<String>,
}

/// A schema with the name that it has, if it has one.
type Named<'a> = (Option<&'a str>, &'a Value);

fn resolved<'a>(document: &'a Value, schema: &'a Value) -> Named<'a> {
    let (mut name, mut schema) = (None, schema);
    while let Some(location) = schema["$ref"].as_str() {
        name = location.rsplit('/').next();
        schema = &document["components"]["schemas"][name.unwrap_or_default()];
    }
    (name, schema)
}

/// What a value can be, without `null`: each variant of a union, or the schema itself.
fn variants<'a>(document: &'a Value, schema: &'a Value) -> Vec<Named<'a>> {
    let (name, schema) = resolved(document, schema);
    match schema["oneOf"].as_array() {
        Some(all) => {
            let all = all.iter().filter(|it| it["type"] != "null");
            all.flat_map(|it| variants(document, it)).collect()
        }
        None => vec![(name, schema)],
    }
}

fn may_be_null(document: &Value, schema: &Value) -> bool {
    let (_, schema) = resolved(document, schema);
    let types = schema["type"].as_array().into_iter().flatten();
    let variants = schema["oneOf"].as_array().into_iter().flatten();
    types.into_iter().any(|it| it == "null")
        || variants
            .into_iter()
            .any(|it| it["type"] == "null" || may_be_null(document, it))
}

/// The JSON types that a value can have, but for `null`.
fn types(schema: &Value) -> BTreeSet<&str> {
    let one = &schema["type"];
    let all = one
        .as_array()
        .map_or(std::slice::from_ref(one), Vec::as_slice);
    let all = all.iter().filter_map(Value::as_str);
    all.filter(|it| *it != "null").collect()
}

fn words(schema: &Value) -> BTreeSet<&str> {
    let words = schema["enum"].as_array().into_iter().flatten();
    words.filter_map(Value::as_str).collect()
}

/// The fields that can have one word alone, such as `kind=page`: they say which variant of a union this is.
fn marks(document: &Value, schema: &Value) -> BTreeSet<String> {
    let fields = schema["properties"].as_object().into_iter().flatten();
    let marks = fields.filter_map(|(name, field)| {
        let words = words(resolved(document, field).1);
        let word = words.first().filter(|_| words.len() == 1)?;
        Some(format!("{name}={word}"))
    });
    marks.collect()
}

fn required(schema: &Value) -> BTreeSet<&str> {
    let names = schema["required"].as_array().into_iter().flatten();
    names.filter_map(Value::as_str).collect()
}

/// The media types of a body or of an answer, each with its schema.
fn contents(holder: &Value) -> impl Iterator<Item = (&String, &Value)> {
    let all = holder["content"].as_object().into_iter().flatten();
    all.map(|(kind, content)| (kind, &content["schema"]))
}

/// The successful answer.
fn answer(route: &Value) -> &Value {
    let mut all = route["responses"].as_object().into_iter().flatten();
    // A 206 is a part of the same bytes.
    let success = all.find(|(status, _)| status.starts_with('2') && *status != "206");
    success.map_or(&Value::Null, |(_, answer)| answer)
}

impl<'a> Walk<'a> {
    fn say(&mut self, at: &str, what: &str) {
        self.found.insert(format!("{at}: {what}"));
    }

    fn route(&mut self, old: &'a Value, new: &'a Value) {
        let id = old["operationId"].as_str().unwrap_or_default();
        if !new.is_object() {
            return self.say(id, "gone");
        }
        self.parameters(id, old, new);
        let (before, now) = (&old["requestBody"], &new["requestBody"]);
        self.content(&format!("{id} body"), before, now, Way::Request);
        if before.is_null() && !now.is_null() {
            self.say(&format!("{id} body"), "required now");
        }
        let at = format!("{id} answer");
        self.content(&at, answer(old), answer(new), Way::Answer);
    }

    fn parameters(&mut self, id: &str, old: &'a Value, new: &'a Value) {
        let all = |route: &'a Value| route["parameters"].as_array().into_iter().flatten();
        for before in all(old) {
            let at = format!("{id}?{}", before["name"].as_str().unwrap_or_default());
            match all(new).find(|it| it["name"] == before["name"]) {
                Some(now) => self.value(&at, &before["schema"], &now["schema"], Way::Request),
                None => self.say(&at, "gone"),
            }
        }
        for now in all(new).filter(|it| it["required"] == true) {
            let before = all(old).find(|it| it["name"] == now["name"]);
            if before.is_none_or(|it| it["required"] != true) {
                let at = format!("{id}?{}", now["name"].as_str().unwrap_or_default());
                self.say(&at, "required now");
            }
        }
    }

    fn content(&mut self, at: &str, old: &'a Value, new: &'a Value, way: Way) {
        for (kind, before) in contents(old) {
            match contents(new).find(|(other, _)| *other == kind) {
                Some((_, now)) if before.is_object() => self.value(at, before, now, way),
                Some(_) => {}
                None => self.say(at, "gone"),
            }
        }
    }

    fn value(&mut self, at: &str, old: &'a Value, new: &'a Value, way: Way) {
        let names = (resolved(self.old, old).0, resolved(self.new, new).0);
        let is_named = names.0.is_some() || names.1.is_some();
        if is_named && !self.seen.insert((names.0, names.1, way)) {
            return;
        }
        let at = names.0.unwrap_or(at);
        // In a request it says the same as nothing.
        if way == Way::Answer && may_be_null(self.new, new) && !may_be_null(self.old, old) {
            self.say(at, "can be null now");
        }
        let (before, now) = (variants(self.old, old), variants(self.new, new));
        if let ([(_, before)], [(_, now)]) = (before.as_slice(), now.as_slice()) {
            return self.one(at, before, now, way);
        }
        for (name, variant) in before {
            let marks_of_it = marks(self.old, variant);
            let is_it = |(other, it): &&Named<'a>| {
                if marks_of_it.is_empty() {
                    *other == name && types(it) == types(variant)
                } else {
                    !marks_of_it.is_disjoint(&marks(self.new, it))
                }
            };
            let found = now.iter().find(is_it).map(|(_, it)| *it);
            let mark = marks_of_it.first().map(String::as_str).or(name);
            let at = mark.map_or(at.to_owned(), |mark| format!("{at}({mark})"));
            match found {
                Some(now) => self.one(&at, variant, now, way),
                None => self.say(&at, "gone"),
            }
        }
    }

    /// Two that are no unions.
    fn one(&mut self, at: &str, old: &'a Value, new: &'a Value, way: Way) {
        if types(old) != types(new) {
            return self.say(at, "another type");
        }
        // Without a list, every word is taken.
        if way == Way::Request && new["enum"].is_array() {
            for word in words(old).difference(&words(new)) {
                self.say(&format!("{at}({word})"), "gone");
            }
        }
        if old["items"].is_object() && new["items"].is_object() {
            self.value(&format!("{at}[]"), &old["items"], &new["items"], way);
        }
        let (needed, needed_now) = (required(old), required(new));
        for (name, field) in old["properties"].as_object().into_iter().flatten() {
            let at = format!("{at}.{name}");
            match new["properties"].get(name) {
                None => self.say(&at, "gone"),
                Some(now) => self.value(&at, field, now, way),
            }
        }
        let (more, fewer) = (&needed_now - &needed, &needed - &needed_now);
        match way {
            Way::Request => {
                for name in more {
                    self.say(&format!("{at}.{name}"), "required now");
                }
            }
            Way::Answer => {
                let there = |name: &&str| new["properties"].get(*name).is_some();
                for name in fewer.into_iter().filter(there) {
                    self.say(&format!("{at}.{name}"), "can be left out now");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A route that takes and gives a `Thing` of these types.
    fn document(thing: &Value) -> Value {
        let reference = json!({ "schema": { "$ref": "#/components/schemas/Thing" } });
        let content = json!({ "content": { "application/json": reference } });
        json!({
            "paths": { "/api/things": { "post": {
                "operationId": "create_thing",
                "parameters": [{ "name": "show", "schema": { "type": "boolean" } }],
                "requestBody": content,
                "responses": { "201": content },
            } } },
            "components": { "schemas": { "Thing": thing } },
        })
    }

    #[test]
    fn whatever_a_program_would_miss_is_found() {
        let text = json!({ "type": "string" });
        let word = |word: &str| json!({ "type": "string", "enum": [word] });
        let of = |fields: Value, required: Value| json!({ "type": "object", "properties": fields, "required": required });
        let one = of(json!({ "name": text }), json!([]));
        let (a, b) = (
            of(json!({ "kind": word("a") }), json!(["kind"])),
            of(json!({ "kind": word("b") }), json!(["kind"])),
        );
        let itself = json!({ "$ref": "#/components/schemas/Thing" });
        let endless = of(json!({ "name": text, "inner": itself }), json!([]));
        for (old, new, expected) in [
            (&one, &one, vec![]),
            (&endless, &endless, vec![]),
            (
                &one,
                &of(json!({ "name": text, "more": text }), json!([])),
                vec![],
            ),
            (
                &one,
                &of(json!({ "title": text }), json!([])),
                vec!["Thing.name: gone"],
            ),
            (
                &one,
                &of(json!({ "name": text }), json!(["name"])),
                vec!["Thing.name: required now"],
            ),
            (
                &of(json!({ "name": text }), json!(["name"])),
                &one,
                vec!["Thing.name: can be left out now"],
            ),
            (
                &one,
                &of(json!({ "name": { "type": "integer" } }), json!([])),
                vec!["Thing.name: another type"],
            ),
            (
                &one,
                &of(json!({ "name": { "type": ["string", "null"] } }), json!([])),
                vec!["Thing.name: can be null now"],
            ),
            (&a, &json!({ "oneOf": [a, b] }), vec![]),
            (
                &json!({ "oneOf": [a, b] }),
                &json!({ "oneOf": [a, one] }),
                vec!["Thing(kind=b): gone"],
            ),
            (
                &json!({ "type": "string", "enum": ["x", "y"] }),
                &word("x"),
                vec!["Thing(y): gone"],
            ),
        ] {
            let found = between(&document(old), &document(new));
            let found: Vec<_> = found.iter().map(String::as_str).collect();
            assert_eq!(found, expected, "{old} and {new}");
        }
    }

    #[test]
    fn a_route_and_its_parameters_are_looked_at() {
        let old = document(&json!({ "type": "string" }));
        let route = "/paths/~1api~1things/post";
        let after = |change: &dyn Fn(&mut Value)| {
            let mut new = old.clone();
            change(new.pointer_mut(route).unwrap());
            Vec::from_iter(between(&old, &new))
        };
        assert_eq!(after(&|it| *it = Value::Null), ["create_thing: gone"]);
        let without = after(&|it| it["parameters"] = json!([]));
        assert_eq!(without, ["create_thing?show: gone"]);
        let needed = after(&|it| it["parameters"][0]["required"] = true.into());
        assert_eq!(needed, ["create_thing?show: required now"]);
        let silent = after(&|it| it["responses"] = json!({ "204": {} }));
        assert_eq!(silent, ["create_thing answer: gone"]);
        let mut stub = old.clone();
        stub.pointer_mut(route).unwrap()["x-not-built"] = true.into();
        assert_eq!(between(&stub, &json!({})), BTreeSet::new());
    }
}
