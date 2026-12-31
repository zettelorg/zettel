use serde_json::{Value, json};

use crate::testing::{ROUTE, answers, content, good, parameter, read, reference, with};
use crate::{Answer, Named, Operation, Parts, Shape};

/// Reads a route that answers with these fields, and takes these parameters in the query.
fn route_of(fields: &Value, query: &[(&str, Value)]) -> Result<Operation, String> {
    let types = json!({
        "Part": { "type": "object", "properties": fields },
        "NoNext": { "type": "null" },
        "ListLimit": { "type": "integer" },
        "Title": { "type": "string" },
    });
    let parameters = query
        .iter()
        .map(|(name, of)| parameter("query", name, false, of));
    let operation = with(
        good(),
        &json!({
            "operationId": "get_pages", "x-effect": null, "requestBody": null,
            "parameters": parameters.collect::<Vec<_>>(),
            "responses": answers(&reference("Part")),
        }),
    );
    let catalog = read("get /api/pages", operation, &types).map_err(|it| it.to_string())?;
    Ok(catalog.operations()[0].clone())
}

/// What that route answers.
fn list_of(fields: &Value, query: &[(&str, Value)]) -> Result<Shape, String> {
    let answer = route_of(fields, query)?.answer;
    let Answer::Json(shape) = answer else {
        panic!("{answer:?}");
    };
    Ok(shape)
}

fn pages() -> Value {
    json!({ "type": "array", "items": reference("Page") })
}

fn or_null(of: &str) -> Value {
    json!({ "oneOf": [{ "type": "null" }, reference(of)] })
}

#[test]
fn a_list_is_whole_or_comes_in_parts() {
    let list = json!({ "items": pages(), "next": or_null("PageId"), "named": pages() });
    let both = [
        ("after", reference("PageId")),
        ("limit", reference("ListLimit")),
    ];
    let whole = json!({ "items": pages(), "next": reference("NoNext") });
    for (fields, query, expected) in [
        (&list, &both[..], Parts::ByQuery),
        (&whole, &[][..], Parts::Whole),
    ] {
        let found = list_of(fields, query).unwrap();
        let Shape::List { whole, parts } = &found else {
            panic!("{found:?}");
        };
        assert_eq!((whole.name(), *parts), ("Part", expected));
    }
    let thing = list_of(&json!({ "pages": pages() }), &[]).unwrap();
    assert!(matches!(thing, Shape::One(_)), "{thing:?}");
}

/// Otherwise a program would take the first part for everything, or would have to know each list by itself.
#[test]
fn a_list_of_another_shape_is_refused() {
    let next = or_null("PageId");
    let list = json!({ "items": pages(), "next": next });
    let whole = json!({ "items": pages(), "next": reference("NoNext") });
    let (after, limit) = (
        ("after", reference("PageId")),
        ("limit", reference("ListLimit")),
    );
    let (title, id) = (
        ("after", reference("Title")),
        ("limit", reference("PageId")),
    );
    let before = ("before", reference("PageId"));
    for (fields, query, said) in [
        (
            &json!({ "pages": pages(), "next": next }),
            vec![&after, &limit],
            "as `items` and a `next`",
        ),
        (
            &json!({ "items": pages() }),
            vec![],
            "as `items` and a `next`",
        ),
        (
            &json!({ "items": reference("Page"), "next": next }),
            vec![&after, &limit],
            "as `items` and a `next`",
        ),
        (&list, vec![], "comes in parts"),
        (&list, vec![&after], "comes in parts"),
        (&list, vec![&limit], "comes in parts"),
        (&list, vec![&title, &limit], "comes in parts"),
        (&list, vec![&after, &id], "comes in parts"),
        (&whole, vec![&limit], "always whole"),
        (&whole, vec![&after], "always whole"),
        (&list, vec![&before, &limit], "never with `before`"),
    ] {
        let query: Vec<_> = query.into_iter().cloned().collect();
        let refused = list_of(fields, &query).unwrap_err();
        assert!(refused.contains(said), "{fields}: {refused}");
    }
}

/// It can never say that it goes on, so a list that grows could not begin to come in parts.
#[test]
fn a_bare_list_is_refused() {
    let list = json!({ "responses": answers(&pages()) });
    let refused = read(ROUTE, with(good(), &list), &json!({})).unwrap_err();
    assert!(refused.to_string().contains("a bare list"), "{refused}");
}

/// Whoever reads the name of a route knows how to read its answer.
#[test]
fn what_is_called_a_list_answers_with_one() {
    let one = json!({
        "operationId": "list_pages", "x-effect": null, "x-token": "read", "requestBody": null, "parameters": null,
    });
    let refused = read("get /api/pages", with(good(), &one), &json!({})).unwrap_err();
    assert!(
        refused.to_string().contains("answers with a list"),
        "{refused}"
    );
}

/// One type is the limit of every list, and each says beside it how much of it there is at once.
#[test]
fn a_limit_can_have_a_bound_of_its_own() {
    let list = json!({ "items": pages(), "next": or_null("PageId") });
    let limit = |bound: Value| json!({ "allOf": [reference("ListLimit"), bound] });
    let query = |limit: Value| [("after", reference("PageId")), ("limit", limit)];
    let bounded = limit(json!({ "type": "integer", "maximum": 500 }));
    for (said, most) in [(bounded, Some(500)), (reference("ListLimit"), None)] {
        let route = route_of(&list, &query(said)).unwrap();
        let [_, limit] = route.parameters.as_slice() else {
            panic!("{route:?}");
        };
        assert!(matches!(&limit.value, Named::One(of) if of.name() == "ListLimit"));
        assert_eq!(limit.most, most);
    }
    for other in [json!({ "type": "integer" }), reference("Title")] {
        let refused = list_of(&list, &query(limit(other))).unwrap_err();
        assert!(refused.contains("has no name of its own"), "{refused}");
    }
}

/// A search says in its body where to go on.
#[test]
fn a_list_may_be_asked_for_with_a_body() {
    let search = |after: Value| {
        let types = json!({
            "Found": { "type": "object", "properties": {
                "items": pages(), "words": pages(), "next": or_null("Place"),
            } },
            "Search": { "type": "object", "properties": {
                "after": after, "limit": reference("ListLimit"),
            } },
            "ListLimit": { "type": "integer" },
            "Place": { "type": "string" },
            "Title": { "type": "string" },
        });
        let operation = with(
            good(),
            &json!({
                "operationId": "search_pages", "x-effect": "read", "x-token": "read", "parameters": null,
                "requestBody": { "content": content(&reference("Search")), "required": true },
                "responses": answers(&reference("Found")),
            }),
        );
        read("post /api/search", operation, &types).map_err(|it| it.to_string())
    };
    let found = search(or_null("Place")).unwrap();
    let answer = &found.operations()[0].answer;
    let Answer::Json(Shape::List { whole, parts }) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!((whole.name(), *parts), ("Found", Parts::ByBody));
    let refused = search(or_null("Title")).unwrap_err();
    assert!(refused.contains("comes in parts"), "{refused}");
}
