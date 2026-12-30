use serde_json::{Value, json};

use super::{Asked, Field, Kind, Need, SchemaRef, Schemas};
use crate::testing::{document, reference};
use crate::{Body, Catalog};

fn schemas(types: &Value) -> Schemas {
    let (schemas, problems) = Schemas::read(document(&[], types).components.as_ref());
    assert_eq!(problems, []);
    schemas
}

fn at(schemas: &Schemas, name: &str) -> SchemaRef {
    let location = format!("#/components/schemas/{name}");
    schemas.at(&location).expect("a type of the document")
}

fn fields(types: &Value, name: &str) -> Vec<Field> {
    let schemas = schemas(types);
    schemas.fields(&at(&schemas, name)).expect("fields").all
}

fn field(types: &Value, name: &str, field: &str) -> Field {
    let mut fields = fields(types, name).into_iter();
    fields.find(|it| it.name == field).expect("the field")
}

const JSON: Kind = Kind::Json { has_secret: false };

fn words(words: &[&str]) -> Kind {
    Kind::Words(words.iter().map(|word| (*word).to_owned()).collect())
}

fn with(tag: &str, words: &[&str]) -> Asked {
    Asked::With {
        tag: tag.to_owned(),
        words: words.iter().map(|word| (*word).to_owned()).collect(),
    }
}

/// An object in which all of these are required.
fn object(properties: &Value) -> Value {
    let names: Vec<_> = properties.as_object().unwrap().keys().collect();
    json!({ "type": "object", "properties": properties, "required": names })
}

fn word(word: &str) -> Value {
    json!({ "type": "string", "enum": [word] })
}

/// What the types of the API look like in the document.
fn types() -> Value {
    json!({
        "Color": { "type": "string", "enum": ["red", "blue"], "description": "The color." },
        "Password": { "type": "string", "format": "password" },
        "Place": object(&json!({ "page_id": reference("PageId") })),
        "Pet": object(&json!({
            "id": reference("PageId"),
            "name": { "type": "string", "description": "What to call it." },
            "age": { "type": "integer", "format": "int32" },
            "weight": { "type": "number" },
            "is_wild": { "type": "boolean" },
            "password": reference("Password"),
            "color": { "$ref": "#/components/schemas/Color", "description": "Of the fur." },
            "place": reference("Place"),
            "friends": { "type": "array", "items": reference("PageId") },
            "notes": { "type": "object" },
        })),
        "Optional": { "type": "object", "properties": {
            "color": { "oneOf": [
                { "type": "null" },
                { "$ref": "#/components/schemas/Color", "description": "Of the fur." },
            ] },
            "name": { "type": ["string", "null"] },
            "place": { "oneOf": [reference("Place"), { "type": "null" }] },
            "nick": { "type": "string" },
            "mood": reference("Mood"),
        } },
        "Mood": { "oneOf": [{ "type": "string" }, { "type": "null" }] },
        "Edit": { "oneOf": [
            object(&json!({ "edit": word("rename"), "name": { "type": "string" } })),
            object(&json!({ "edit": word("paint"), "color": reference("Color") })),
            object(&json!({ "edit": word("clear") })),
        ] },
    })
}

#[test]
fn a_field_says_what_it_takes() {
    let types = types();
    let place = at(&schemas(&types), "Place");
    let id = at(&schemas(&types), "PageId");
    for (name, kind) in [
        ("id", Kind::Id(id.clone())),
        ("name", Kind::Text),
        ("age", Kind::Integer),
        ("weight", Kind::Number),
        ("is_wild", Kind::Boolean),
        ("password", Kind::Secret),
        ("color", words(&["red", "blue"])),
        ("place", Kind::Fields(place)),
        ("friends", Kind::List(Box::new(Kind::Id(id)))),
        ("notes", Kind::Json { has_secret: false }),
    ] {
        let found = field(&types, "Pet", name);
        assert_eq!(found.kind, kind, "{name}");
        assert!(found.is_required(), "{name}");
    }
    assert_eq!(field(&types, "Pet", "name").help, "What to call it.");
    assert_eq!(
        field(&types, "Pet", "color").help,
        "Of the fur.\nThe color."
    );
}

#[test]
fn a_field_that_may_be_null_keeps_its_kind_and_its_words() {
    let types = types();
    let place = at(&schemas(&types), "Place");
    for (name, need, kind) in [
        ("color", Need::ValueOrNull, words(&["red", "blue"])),
        ("name", Need::ValueOrNull, Kind::Text),
        ("place", Need::ValueOrNull, Kind::Fields(place)),
        ("nick", Need::Nothing, Kind::Text),
        ("mood", Need::ValueOrNull, Kind::Text),
    ] {
        let found = field(&types, "Optional", name);
        assert_eq!((found.need, &found.kind), (need, &kind), "{name}");
        assert!(!found.is_required(), "{name}");
    }
    assert_eq!(
        field(&types, "Optional", "color").help,
        "Of the fur.\nThe color."
    );
}

#[test]
fn the_variants_of_a_union_are_put_together() {
    let types = types();
    let edit = field(&types, "Edit", "edit");
    assert_eq!(edit.kind, words(&["rename", "paint", "clear"]));
    assert!(edit.is_required());
    assert_eq!(
        field(&types, "Edit", "name").asked,
        with("edit", &["rename"])
    );
    let color = field(&types, "Edit", "color");
    assert_eq!(color.asked, with("edit", &["paint"]));
    assert_eq!(color.kind, words(&["red", "blue"]));
    assert!(!color.is_required());
    assert_eq!(fields(&types, "Edit").len(), 3);
}

/// Three variants have `size`, and each something of its own.
#[test]
fn a_field_of_several_variants_fits_all_of_them() {
    let small = json!({ "type": "string", "enum": ["small", "tiny"] });
    let big = json!({ "type": ["string", "null"], "enum": ["big", "small"] });
    let variant = |kind: &str, size: &Value, id: &Value| {
        let mut all = object(&json!({ "kind": word(kind), "size": size, "id": id }));
        all["required"] = json!(["kind", "id"]);
        if size["type"] == "string" {
            all["required"] = json!(["kind", "id", "size"]);
        }
        all
    };
    let id = reference("PageId");
    let types = json!({ "Box": { "oneOf": [
        variant("a", &small, &id),
        variant("b", &big, &id),
        variant("c", &small, &json!({ "type": "integer" })),
        object(&json!({ "kind": word("d") })),
    ] } });
    let size = field(&types, "Box", "size");
    assert_eq!(size.kind, words(&["small", "tiny", "big"]));
    assert_eq!(size.need, Need::ValueOrNull);
    assert_eq!(size.asked, with("kind", &["a", "b", "c"]));
    // An id in one variant and a number in another: no flag can say which.
    assert_eq!(field(&types, "Box", "id").kind, JSON);
}

#[test]
fn a_field_is_required_when_every_variant_requires_it() {
    let variant = |kind: &str, required: Value| {
        let mut all = object(&json!({ "kind": word(kind), "name": { "type": "string" } }));
        all["required"] = required;
        all
    };
    let both = json!(["kind", "name"]);
    let union = |second: Value| json!({ "Pet": { "oneOf": [variant("a", both.clone()), variant("b", second)] } });
    assert!(field(&union(both.clone()), "Pet", "name").is_required());
    assert!(!field(&union(json!(["kind"])), "Pet", "name").is_required());
}

#[test]
fn parts_of_an_object_are_put_together() {
    let types = json!({
        "Base": object(&json!({ "id": reference("PageId") })),
        "Whole": { "allOf": [reference("Base"), object(&json!({ "name": { "type": "string" } }))] },
    });
    let names: Vec<_> = fields(&types, "Whole")
        .into_iter()
        .map(|it| it.name)
        .collect();
    assert_eq!(names, ["id", "name"]);
}

#[test]
fn what_has_no_fields_is_given_as_a_whole() {
    let untagged = json!({ "oneOf": [
        object(&json!({ "name": { "type": "string" } })),
        object(&json!({ "id": reference("PageId") })),
    ] });
    // Whether `name` is asked for would take two words to say.
    let nested = json!({ "oneOf": [
        { "allOf": [reference("Edit"), object(&json!({ "kind": word("edit") }))] },
        object(&json!({ "kind": word("nothing") })),
    ] });
    let types = json!({
        "Untagged": untagged,
        "Edit": types()["Edit"],
        "Color": types()["Color"],
        "Nested": nested,
        "List": { "type": "array", "items": reference("PageId") },
        "Itself": { "oneOf": [reference("Itself"), { "type": "null" }] },
    });
    let schemas = schemas(&types);
    for name in ["Untagged", "Nested", "List", "Itself", "PageId"] {
        assert_eq!(schemas.fields(&at(&schemas, name)), None, "{name}");
    }
    let kind = |name| schemas.kind(&at(&schemas, name));
    let id = Kind::Id(at(&schemas, "PageId"));
    assert_eq!(kind("Untagged"), JSON);
    assert_eq!(kind("Nested"), JSON);
    assert_eq!(kind("List"), Kind::List(Box::new(id.clone())));
    assert_eq!(kind("Itself"), JSON);
    assert_eq!(kind("PageId"), id);
}

/// `Block` has blocks in it, and `Body` has a block.
fn tree() -> Value {
    json!({
        "Block": object(&json!({
            "text": { "type": "string" },
            "children": { "type": "array", "items": reference("Block") },
        })),
        "Body": object(&json!({ "id": reference("PageId"), "root": reference("Block") })),
    })
}

/// Whoever makes flags follows `Kind::Fields` until there are none, so that must not go round.
#[test]
fn a_type_that_contains_itself_is_given_as_a_whole() {
    assert_eq!(
        field(&tree(), "Block", "children").kind,
        Kind::List(Box::new(JSON))
    );
    assert_eq!(field(&tree(), "Body", "root").kind, JSON);
}

#[test]
fn everything_in_a_type_is_reachable() {
    let schemas = schemas(&tree());
    let names = |name| {
        let found = schemas.reachable(&at(&schemas, name)).into_iter();
        found.map(|it| it.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(names("Body"), ["Block", "Body", "PageId"]);
    assert_eq!(names("Block"), ["Block"]);
}

#[test]
fn every_place_that_holds_a_schema_is_looked_into() {
    let holds = |schema: Value| {
        let schemas = schemas(&json!({ "Holder": schema }));
        schemas.reachable(&at(&schemas, "Holder")).len() == 2
    };
    let id = reference("PageId");
    for schema in [
        json!({ "type": "object", "properties": { "items": id } }),
        json!({ "type": "object", "additionalProperties": id }),
        json!({ "type": "array", "items": id }),
        json!({ "type": "array", "items": { "type": "array", "items": id } }),
        json!({ "oneOf": [id] }),
        json!({ "anyOf": [id] }),
        json!({ "allOf": [id] }),
    ] {
        assert!(holds(schema.clone()), "{schema}");
    }
    let example = json!({ "type": "object", "example": { "items": id }, "properties": {} });
    assert!(!holds(example));
}

#[test]
fn small_types_are_written_out_and_shared_ones_are_defined_once() {
    let types = json!({
        "Color": { "type": "string", "enum": ["red"], "description": "The color.", "x-note": 1 },
        "Once": object(&json!({ "x-ray": { "type": "string", "pattern": "^a$" } })),
        "Twice": object(&json!({ "color": reference("Color") })),
        "Whole": object(&json!({
            "color": { "$ref": "#/components/schemas/Color", "description": "Of the fur." },
            "once": reference("Once"),
            "one": reference("Twice"),
            "other": { "$ref": "#/components/schemas/Twice", "description": "Another." },
        })),
    });
    let schemas = schemas(&types);
    let written = schemas.written_out(&at(&schemas, "Whole"));
    let color = json!({ "type": "string", "enum": ["red"], "description": "The color." });
    assert_eq!(
        written.schema,
        object(&json!({
            "color": { "type": "string", "enum": ["red"], "description": "Of the fur.\nThe color." },
            "once": object(&json!({ "x-ray": { "type": "string" } })),
            "one": { "$ref": "#/$defs/Twice" },
            "other": { "$ref": "#/$defs/Twice", "description": "Another." },
        }))
    );
    let defs: Vec<_> = written.defs.into_iter().collect();
    assert_eq!(
        defs,
        [("Twice".to_owned(), object(&json!({ "color": color })))]
    );
}

#[test]
fn writing_out_a_type_that_contains_itself_ends() {
    let schemas = schemas(&tree());
    let written = schemas.written_out(&at(&schemas, "Body"));
    let block = json!({ "$ref": "#/$defs/Block" });
    assert_eq!(written.schema["properties"]["root"], block);
    assert_eq!(written.schema["properties"]["id"]["format"], "uuid");
    assert_eq!(written.defs.len(), 1);
    assert_eq!(
        written.defs["Block"]["properties"]["children"]["items"],
        block
    );

    let itself = schemas.written_out(&at(&schemas, "Block"));
    assert_eq!(itself.schema, block);
    assert_eq!(itself.defs, written.defs);
}

/// Its words are there for a command and for a tool, so whoever moves a page can say which one they mean.
#[test]
fn moving_a_page_can_be_asked_for_and_accepted() {
    let file = include_str!("../../../api/openapi.json");
    let catalog = Catalog::read(&serde_json::from_str(file).unwrap()).unwrap();
    let Body::Json(body) = &catalog.find("move_page").unwrap().body else {
        panic!("a body");
    };
    let fields = catalog.schemas().fields(body).unwrap().all;
    let consent = fields.iter().find(|it| it.name == "access_change");
    assert_eq!(consent.unwrap().kind, words(&["ask", "accept"]));
    let written = catalog.schemas().written_out(body);
    assert_eq!(
        written.schema["properties"]["access_change"]["enum"],
        json!(["ask", "accept"])
    );
}

#[test]
fn a_union_says_which_field_is_its_tag() {
    let schemas = schemas(&types());
    let tag = |name| schemas.fields(&at(&schemas, name)).unwrap().tag;
    assert_eq!(tag("Edit").unwrap(), "edit");
    assert_eq!(tag("Pet"), None);
}

/// Two variants say `a`, so nobody could tell which of them is meant.
#[test]
fn a_tag_has_another_word_in_every_variant() {
    let twice = json!({ "Pet": { "oneOf": [
        object(&json!({ "kind": word("a"), "name": { "type": "string" } })),
        object(&json!({ "kind": word("a"), "id": reference("PageId") })),
    ] } });
    let schemas = schemas(&twice);
    assert_eq!(schemas.fields(&at(&schemas, "Pet")), None);
}

/// Nobody asks for these on a command line, where a secret would be seen.
#[test]
fn what_is_given_as_a_whole_says_that_it_has_a_secret() {
    let either = |one: Value, other: Value| {
        let variant =
            |kind: &str, value: Value| object(&json!({ "kind": word(kind), "value": value }));
        json!({ "oneOf": [variant("a", one), variant("b", other)] })
    };
    let text = json!({ "type": "string" });
    let secret = json!({ "type": "string", "format": "secret" });
    let types = json!({
        "Password": secret,
        "Holder": object(&json!({ "password": reference("Password") })),
        "Untagged": { "oneOf": [reference("Holder"), reference("PageId")] },
        "Map": { "type": "object", "additionalProperties": reference("Password") },
        "Inline": { "type": "object", "additionalProperties": {
            "type": "string", "format": "secret",
        } },
        "Tree": object(&json!({
            "password": reference("Password"),
            "below": { "type": "array", "items": reference("Tree") },
        })),
        "Mixed": either(text.clone(), secret),
        "MixedList": either(
            json!({ "type": "array", "items": reference("Password") }),
            reference("PageId"),
        ),
        "MixedObject": either(reference("Holder"), text),
        "Plain": { "type": "object", "additionalProperties": reference("PageId") },
    });
    let hidden = Kind::Json { has_secret: true };
    let all = schemas(&types);
    for name in ["Untagged", "Map", "Inline", "Tree"] {
        assert_eq!(all.kind(&at(&all, name)), hidden, "{name}");
    }
    assert_eq!(all.kind(&at(&all, "Plain")), JSON);
    for name in ["Mixed", "MixedList", "MixedObject"] {
        assert_eq!(field(&types, name, "value").kind, hidden, "{name}");
    }
}

#[test]
fn a_type_that_hides_something_is_refused() {
    let problems = |schema: Value| {
        let types = json!({ "Pet": schema });
        let (_, problems) = Schemas::read(document(&[], &types).components.as_ref());
        problems.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let inner = object(&json!({ "password": { "type": "string", "format": "password" } }));
    let inline = "Pet: has an object inside another";
    for (schema, want) in [
        (object(&json!({ "with": inner })), inline),
        (json!({ "type": "array", "items": inner }), inline),
        (
            json!({ "oneOf": [object(&json!({ "with": inner }))] }),
            inline,
        ),
        (
            object(&json!({ "with": { "oneOf": [inner, { "type": "null" }] } })),
            inline,
        ),
        (
            object(&json!({ "id": { "type": "string", "format": "uuid" } })),
            "Pet: has an id without a type",
        ),
        (
            json!({ "type": "string", "format": "secrets" }),
            "Pet: the format \"secrets\" is not in",
        ),
        (
            object(&json!({ "it": { "type": "string", "format": "passwd" } })),
            "Pet: the format \"passwd\" is not in",
        ),
    ] {
        let found = problems(schema.clone());
        assert_eq!(found.len(), 1, "{schema}: {found:?}");
        assert!(found[0].starts_with(want), "wanted {want:?} in {found:?}");
    }
    assert_eq!(problems(json!({ "oneOf": [inner.clone()] })), [""; 0]);
    assert_eq!(problems(json!({ "allOf": [inner] })), [""; 0]);
}

#[test]
fn a_field_names_its_type() {
    let types = json!({
        "Password": { "type": "string", "format": "password" },
        "Account": object(&json!({
            "new": reference("Password"),
            "maybe": { "oneOf": [reference("Password"), { "type": "null" }] },
            "plain": { "type": "string" },
        })),
        "Change": { "oneOf": [
            object(&json!({ "to": word("one"), "same": reference("Password"), "other": reference("PageId") })),
            object(&json!({ "to": word("two"), "same": reference("Password"), "other": reference("Password") })),
        ] },
    });
    let of = |name, wanted| {
        field(&types, name, wanted)
            .of
            .map(|of| of.name().to_owned())
    };
    let password = Some("Password".to_owned());
    assert_eq!(of("Account", "new"), password);
    assert_eq!(of("Account", "maybe"), password);
    assert_eq!(of("Account", "plain"), None);
    assert_eq!(of("Change", "same"), password);
    assert_eq!(of("Change", "other"), None);
}
