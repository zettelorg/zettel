use serde_json::json;
use zettel_tools::Tools;

use super::*;
use crate::testing::catalog_of_the_api;

/// Holds an argument in short to what it is as a whole, and says whether it is without its fields.
fn leaves_out_fields(argument: &str, (short, known): (&Value, &Value), about: &str) -> bool {
    if argument == SAID_ELSEWHERE.0 {
        assert_eq!(short["type"], known["type"], "{about}");
        return false;
    }
    if argument.ends_with(AN_ID) {
        assert_eq!(*short, json!({ "type": known["type"] }), "{about}");
        return false;
    }
    if short == known {
        return false;
    }
    let said = short["description"].as_str().unwrap();
    assert!(said.ends_with(FIELDS), "{about}: {said}");
    assert!(has_fields(known), "{about}");
    true
}

/// Whoever reads only this knows what they do not know, and whatever they are told is so.
#[test]
fn what_is_left_out_is_said_to_be_and_the_rest_is_true() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let (mut texts, mut fields) = (0, 0);
    for tool in tools.all() {
        let (text, schema) = in_short(tool);
        let name = tool.name();
        if text != tool.text() {
            let said = text.strip_suffix(MORE).unwrap().trim_end();
            assert!(tool.text().starts_with(said) && !said.is_empty(), "{name}");
            texts += 1;
        }
        // The same arguments have to be there, and none of another name may be.
        let whole = for_a_list(tool.schema().as_ref().clone());
        assert_eq!(schema.get("required"), whole.get("required"), "{name}");
        let of = |schema: &JsonObject| schema["properties"].as_object().unwrap().clone();
        let (short, known) = (of(&schema), of(&whole));
        assert!(short.keys().eq(known.keys()), "{name}");
        for (argument, short) in &short {
            let about = format!("{name}: {argument}");
            fields += usize::from(leaves_out_fields(
                argument,
                (short, &known[argument]),
                &about,
            ));
        }
        let all = serde_json::to_string(&*schema).unwrap();
        assert!(!all.contains("$ref") && !all.contains("$defs"), "{name}");
    }
    assert!(texts > 10 && fields > 2, "{texts}, {fields}");
}

/// A model that has only this knows how to say where a page goes.
#[test]
fn where_a_page_goes_is_said_in_plain_arguments_in_short_too() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    for name in ["move_pages", "restore_pages"] {
        let (_, schema) = in_short(tools.find(name).unwrap());
        let arguments = &schema["properties"];
        for id in [
            "parent_page_id",
            "space_id",
            "before_page_id",
            "after_page_id",
        ] {
            assert_eq!(arguments[id]["type"], "string", "{name}: {id}");
        }
        assert_eq!(arguments["position"]["enum"], json!(["first", "last"]));
    }
}

#[test]
fn an_argument_with_fields_keeps_what_it_is_and_its_type() {
    let long = json!({ "a": { "description": "x".repeat(FEW), "type": "string" } });
    let object =
        |about: &str| json!({ "type": "object", "description": about, "properties": long });
    let variants = json!({ "oneOf": [object("One"), object("Two")] });
    let maybe = json!({ "oneOf": [object("One"), { "type": "null" }] });
    let list = json!({ "type": "array", "items": object("One") });
    let with =
        |about: &str, of: &str| json!({ "description": format!("{about}{FIELDS}"), "type": of });
    for (argument, short) in [
        (object("Who."), with("Who. ", "object")),
        (variants, with("", "object")),
        (maybe, json!({ "description": FIELDS })),
        (list, with("", "array")),
    ] {
        assert!(has_fields(&argument));
        assert_eq!(named_only(&argument), short);
    }
    let small = json!({ "type": "object", "properties": { "a": { "type": "string" } } });
    let elsewhere = json!({ "$ref": "#/$defs/Block" });
    assert_eq!((has_fields(&small), has_fields(&elsewhere)), (false, true));
}
