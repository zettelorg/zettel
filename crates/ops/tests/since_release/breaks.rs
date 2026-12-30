//! What a program that was written for one document would miss in another: a route, a parameter, a field, a variant or a word
//! that is gone, a value of another type or kind, a limit that is tighter, and something that has to be sent now.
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
    /// The pairs of schemas that were compared, or are being compared, by where they are in the two documents: some contain
    /// themselves, by whatever name.
    seen: BTreeSet<(*const Value, *const Value, Way)>,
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

/// Whether nothing is in a value of it: then a name for it says no more than the place where it is.
fn is_plain(schema: &Value) -> bool {
    let types = types(schema);
    !types.is_empty() && !types.contains("object") && !types.contains("array")
}

/// What a text has to be. The formats of an id are one: today's says only that it is read in more forms than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Text<'a> {
    /// Whatever somebody writes.
    Free,
    /// The id of what the type is called after, if it has a name.
    Id(Option<&'a str>),
    Format(&'a str),
}

impl<'a> Text<'a> {
    /// `None` if it is no text.
    fn of((name, schema): Named<'a>) -> Option<Self> {
        types(schema)
            .contains("string")
            .then(|| match schema["format"].as_str() {
                // Whatever is refused in one of these is in its limits.
                None | Some("single-line" | "several-lines") => Self::Free,
                Some("uuid" | "id") => Self::Id(name),
                Some(other) => Self::Format(other),
            })
    }

    /// Whether whoever expects `self` can do with `other`.
    fn takes(self, other: Self) -> bool {
        match (self, other) {
            (Self::Free, _) => true,
            (Self::Id(Some(wanted)), Self::Id(Some(given))) => wanted == given,
            (Self::Id(_), Self::Id(_)) => true,
            (Self::Format(wanted), Self::Format(given)) => wanted == given,
            (Self::Id(_), Self::Free | Self::Format(_))
            | (Self::Format(_), Self::Free | Self::Id(_)) => false,
        }
    }
}

/// What a value may have at most, and at least.
const UPPER: [&str; 5] = [
    "maxLength",
    "maximum",
    "exclusiveMaximum",
    "maxItems",
    "maxProperties",
];
const LOWER: [&str; 5] = [
    "minLength",
    "minimum",
    "exclusiveMinimum",
    "minItems",
    "minProperties",
];

/// The limits that leave less room than before.
fn tighter(old: &Value, new: &Value) -> Vec<&'static str> {
    let cuts = |name: &str, is_tighter: fn(f64, f64) -> bool| {
        let (before, now) = (old[name].as_f64(), new[name].as_f64());
        now.is_some_and(|now| before.is_none_or(|before| is_tighter(now, before)))
    };
    let upper = UPPER
        .into_iter()
        .filter(|it| cuts(it, |now, was| now < was));
    // Every length and every number of things is 0 at least.
    let says_nothing = |name: &str| name.starts_with("min") && name != "minimum" && new[name] == 0;
    let lower = LOWER.into_iter().filter(|it| !says_nothing(it));
    let lower = lower.filter(|it| cuts(it, |now, was| now > was));
    let pattern = new["pattern"].is_string() && new["pattern"] != old["pattern"];
    let pattern = pattern.then_some("pattern");
    upper.chain(lower).chain(pattern).collect()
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
        if now["required"] == true && before["required"] != true {
            self.say(&format!("{id} body"), "required now");
        }
        let at = format!("{id} answer");
        self.content(&at, answer(old), answer(new), Way::Answer);
    }

    fn parameters(&mut self, id: &str, old: &'a Value, new: &'a Value) {
        let all = |route: &'a Value| route["parameters"].as_array().into_iter().flatten();
        // One in the path is not the one of that name in the query.
        let is_it =
            |one: &Value, other: &Value| one["name"] == other["name"] && one["in"] == other["in"];
        for before in all(old) {
            let at = format!("{id}?{}", before["name"].as_str().unwrap_or_default());
            match all(new).find(|it| is_it(it, before)) {
                Some(now) => self.value(&at, &before["schema"], &now["schema"], Way::Request),
                None => self.say(&at, "gone"),
            }
        }
        for now in all(new).filter(|it| it["required"] == true) {
            let before = all(old).find(|it| is_it(it, now));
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
        let ((name, before), (name_now, now)) = (resolved(self.old, old), resolved(self.new, new));
        let is_plain = is_plain(before) && is_plain(now);
        let pair = (std::ptr::from_ref(before), std::ptr::from_ref(now), way);
        if !is_plain && !self.seen.insert(pair) {
            return;
        }
        // Another name for a plain one can mean another thing, and does so here alone.
        let at = name.filter(|_| !is_plain || name == name_now).unwrap_or(at);
        // In a request it says the same as nothing.
        if way == Way::Answer && may_be_null(self.new, new) && !may_be_null(self.old, old) {
            self.say(at, "can be null now");
        }
        let (before, now) = (variants(self.old, old), variants(self.new, new));
        if let ([before], [now]) = (before.as_slice(), now.as_slice()) {
            return self.one(at, *before, *now, way);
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
            let found = now.iter().find(is_it).copied();
            let mark = marks_of_it.first().map(String::as_str).or(name);
            let at = mark.map_or(at.to_owned(), |mark| format!("{at}({mark})"));
            match found {
                Some(now) => self.one(&at, (name, variant), now, way),
                None => self.say(&at, "gone"),
            }
        }
    }

    /// Two that are no unions.
    fn one(&mut self, at: &str, before: Named<'a>, now: Named<'a>, way: Way) {
        let ((_, old), (_, new)) = (before, now);
        if types(old) != types(new) {
            return self.say(at, "another type");
        }
        if let (Some(old), Some(new)) = (Text::of(before), Text::of(now)) {
            let is_taken = match way {
                Way::Request => new.takes(old),
                Way::Answer => old.takes(new),
            };
            if !is_taken {
                return self.say(at, "another kind of text");
            }
        }
        if way == Way::Request {
            self.narrower(at, old, new);
        }
        if old["items"].is_object() && new["items"].is_object() {
            self.value(&format!("{at}[]"), &old["items"], &new["items"], way);
        }
        let (needed, needed_now) = (required(old), required(new));
        for (name, field) in old["properties"].as_object().into_iter().flatten() {
            let at = format!("{at}.{name}");
            match new["properties"].get(name) {
                None => self.say(&at, "gone"),
                Some(now) => {
                    // One that can be left out reads `null` as that.
                    let is_needed = way == Way::Request && needed_now.contains(name.as_str());
                    if is_needed && may_be_null(self.old, field) && !may_be_null(self.new, now) {
                        self.say(&at, "cannot be null now");
                    }
                    self.value(&at, field, now, way);
                }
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

    /// What a program could send, and is refused now. An answer may get longer.
    fn narrower(&mut self, at: &str, old: &Value, new: &Value) {
        // Without a list, every word is taken.
        if new["enum"].is_array() && !old["enum"].is_array() {
            self.say(at, "only some words now");
        } else if new["enum"].is_array() {
            for word in words(old).difference(&words(new)) {
                self.say(&format!("{at}({word})"), "gone");
            }
        }
        for limit in tighter(old, new) {
            self.say(at, &format!("another `{limit}`"));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A route that takes and gives a `Thing` of these types, which can have others in it.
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
            "components": { "schemas": {
                "Thing": thing,
                "PageId": { "type": "string", "format": "id" },
                "SpaceId": { "type": "string", "format": "id" },
                "Icon": { "type": "object", "properties": { "color": { "type": "string" } } },
            } },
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

    /// A program goes on sending what it sent, and some of that is refused now.
    #[test]
    fn a_request_that_takes_less_is_found() {
        let thing = |field: &Value| json!({ "type": "object", "properties": { "it": field }, "required": ["it"] });
        let named = |name: &str| json!({ "$ref": format!("#/components/schemas/{name}") });
        let maybe = |name: &str| json!({ "oneOf": [named(name), { "type": "null" }] });
        let text = json!({ "type": "string" });
        let format = |format: &str| json!({ "type": "string", "format": format });
        let limit = |kind: &str, name: &str, limit: Value| json!({ "type": kind, name: limit });
        let another_kind = "Thing.it: another kind of text";
        for (old, new, expected) in [
            (
                &text,
                &json!({ "type": "string", "enum": ["a"] }),
                "Thing.it: only some words now",
            ),
            (&named("PageId"), &named("SpaceId"), another_kind),
            (&maybe("PageId"), &maybe("SpaceId"), another_kind),
            (&format("date"), &format("date-time"), another_kind),
            (&text, &named("PageId"), another_kind),
            (&format("uuid"), &named("PageId"), ""),
            (&text, &format("single-line"), ""),
            (
                &maybe("PageId"),
                &named("PageId"),
                "Thing.it: cannot be null now",
            ),
            (
                &limit("string", "maxLength", json!(5)),
                &limit("string", "maxLength", json!(3)),
                "Thing.it: another `maxLength`",
            ),
            (
                &limit("string", "maxLength", json!(3)),
                &limit("string", "maxLength", json!(5)),
                "",
            ),
            (
                &json!({ "type": "integer" }),
                &limit("integer", "maximum", json!(9)),
                "Thing.it: another `maximum`",
            ),
            (
                &limit("integer", "minimum", json!(0)),
                &limit("integer", "minimum", json!(1)),
                "Thing.it: another `minimum`",
            ),
            (&text, &limit("string", "minLength", json!(0)), ""),
            (
                &json!({ "type": "array" }),
                &limit("array", "maxItems", json!(9)),
                "Thing.it: another `maxItems`",
            ),
            (
                &text,
                &limit("string", "pattern", json!("^a$")),
                "Thing.it: another `pattern`",
            ),
        ] {
            let found = between(&document(&thing(old)), &document(&thing(new)));
            let found: Vec<_> = found.iter().map(String::as_str).collect();
            let expected: Vec<_> = Some(expected)
                .filter(|it| !it.is_empty())
                .into_iter()
                .collect();
            assert_eq!(found, expected, "{old} and {new}");
        }
    }

    /// A type that is written out in two places today is another one in each.
    #[test]
    fn every_place_of_a_type_is_looked_at() {
        let icon = json!({ "$ref": "#/components/schemas/Icon" });
        let same = json!({ "type": "object", "properties": { "color": { "type": "string" } } });
        let of = |one: &Value, other: &Value| {
            document(&json!({ "type": "object", "properties": { "a": one, "b": other } }))
        };
        let without = json!({ "type": "object" });
        let found = between(&of(&icon, &icon), &of(&same, &without));
        assert_eq!(Vec::from_iter(found), ["Icon.color: gone"]);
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
        let moved = after(&|it| it["parameters"][0]["in"] = "path".into());
        assert_eq!(moved, ["create_thing?show: gone"]);
        let sent = after(&|it| it["requestBody"]["required"] = true.into());
        assert_eq!(sent, ["create_thing body: required now"]);
        let silent = after(&|it| it["responses"] = json!({ "204": {} }));
        assert_eq!(silent, ["create_thing answer: gone"]);
        let mut stub = old.clone();
        stub.pointer_mut(route).unwrap()["x-not-built"] = true.into();
        assert_eq!(between(&stub, &json!({})), BTreeSet::new());
    }
}
