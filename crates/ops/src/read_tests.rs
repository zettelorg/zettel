use serde_json::{Value, json};

use crate::testing::{
    ROUTE, answers, complaints, content, document, good, only, parameter, read, reference, with,
};
use crate::{
    Answer, Audience, Body, Catalog, Effect, Exposure, Extent, Method, Named, Operation, Place,
    Reason, Shape, TokenNeed,
};

#[test]
fn a_route_is_described_completely() {
    let found = only(ROUTE, good());
    assert_eq!(found.id.as_str(), "change_page");
    assert_eq!(found.method, Method::Put);
    assert_eq!(found.path.as_str(), "/api/pages/{page_id}");
    assert_eq!(
        (found.group.as_str(), found.verb.as_str()),
        ("pages", "change")
    );
    assert_eq!(found.summary, "Changes the title or the icon of a page.");
    assert_eq!(found.details, "`conflict`: the page is in the trash.");
    assert_eq!(found.audience, Audience::Member);
    assert_eq!(found.token, TokenNeed::Write);
    assert_eq!(found.effect, Effect::Change);
    assert!(!found.in_space);
    assert_eq!(found.tool, Exposure::Listed);
    assert!(matches!(&found.body, Body::Json(schema) if schema.name() == "PageEdit"));
    assert!(matches!(&found.answer, Answer::Json(Shape::One(schema)) if schema.name() == "Page"));
    let [id] = found.parameters.as_slice() else {
        panic!("{:?}", found.parameters);
    };
    assert_eq!(
        (id.name.as_str(), id.place, id.required),
        ("page_id", Place::Path, true)
    );
    assert_eq!(id.description, "What it is");
    assert!(matches!(&id.value, Named::One(schema) if schema.name() == "PageId"));
}

#[test]
fn operations_are_sorted_and_found_by_id_and_by_path() {
    let list = json!({
        "operationId": "list_pages", "x-token": "read", "x-effect": null, "parameters": null,
        "requestBody": null,
    });
    let create = json!({ "operationId": "create_page", "parameters": null });
    let trash = json!({ "operationId": "trash_page" });
    let rename = json!({ "operationId": "set_page" });
    let document = document(
        &[
            ("delete /api/pages/{page_id}", with(good(), &trash)),
            ("patch /api/pages/{page_id}", with(good(), &rename)),
            (ROUTE, good()),
            ("post /api/pages", with(good(), &create)),
            ("get /api/pages", with(good(), &list)),
        ],
        &json!({}),
    );
    let catalog = Catalog::read(&document).unwrap();
    let ids: Vec<_> = catalog
        .operations()
        .iter()
        .map(|it| it.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "list_pages",
            "create_page",
            "change_page",
            "set_page",
            "trash_page"
        ]
    );

    let id = |found: Option<&Operation>| found.map(|it| it.id.to_string());
    assert_eq!(id(catalog.find("create_page")).unwrap(), "create_page");
    assert_eq!(catalog.find("create"), None);
    let path = "/api/pages/{page_id}";
    assert_eq!(id(catalog.at(&Method::Put, path)).unwrap(), "change_page");
    assert_eq!(catalog.at(&Method::Get, path), None);
    assert_eq!(catalog.at(&Method::Put, "/api/pages/1"), None);
}

#[test]
fn an_answer_is_one_thing_or_a_list_or_nothing() {
    let answer =
        |responses: Value| only(ROUTE, with(good(), &json!({ "responses": responses }))).answer;
    let list = json!({ "type": "array", "items": reference("Page") });
    let found = answer(answers(&list));
    assert!(matches!(&found, Answer::Json(Shape::List(schema)) if schema.name() == "Page"));

    let nothing = json!({
        "204": { "description": "" },
        "404": { "$ref": "#/components/responses/ApiError" },
    });
    assert_eq!(answer(nothing), Answer::Nothing);
    let bytes =
        json!({ "200": { "description": "", "content": { "application/octet-stream": {} } } });
    assert_eq!(answer(bytes), Answer::Bytes(Extent::Whole));
    assert_eq!(
        answer(json!({ "101": { "description": "" } })),
        Answer::Socket
    );
    assert_eq!(
        answer(json!({ "303": { "description": "" } })),
        Answer::Redirect
    );
}

/// A client that asks for a range of a file gets a 206 instead of the 200.
#[test]
fn bytes_can_be_had_in_ranges() {
    let bytes = json!({ "description": "", "content": { "application/octet-stream": {} } });
    let page = json!({ "description": "", "content": content(&reference("Page")) });
    let both = json!({ "200": bytes, "206": bytes, "304": { "description": "" } });
    let found = only(ROUTE, with(good(), &json!({ "responses": both })));
    assert_eq!(found.answer, Answer::Bytes(Extent::WholeOrRange));
    assert_eq!(found.tool, Exposure::Off(Reason::Bytes));

    for responses in [
        json!({ "206": bytes }),
        json!({ "200": page, "206": bytes }),
        json!({ "200": page, "206": page }),
        json!({ "200": bytes, "206": page }),
        json!({ "200": bytes, "206": { "description": "" } }),
        json!({ "204": { "description": "" }, "206": bytes }),
    ] {
        let found = complaints(&json!({ "responses": responses }), &json!({}));
        let [message] = found.as_slice() else {
            panic!("{responses}: {found:?}");
        };
        assert!(message.contains("a 206 is a range of bytes"), "{message}");
    }
    let three = json!({ "200": bytes, "201": bytes, "206": bytes });
    let found = complaints(&json!({ "responses": three }), &json!({}));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("both 200 and 201"), "{found:?}");
}

#[test]
fn a_body_may_be_bytes_or_nothing() {
    let bytes = json!({ "content": { "application/octet-stream": {} }, "required": true });
    let body = |body: Value| only(ROUTE, with(good(), &json!({ "requestBody": body }))).body;
    assert_eq!(body(bytes), Body::Bytes);
    assert_eq!(body(json!(null)), Body::None);
}

/// Another server chooses what is in the address, and it has no types of ours.
#[test]
fn what_a_redirect_is_called_with_is_not_read() {
    let text = json!({ "type": "string" });
    let found = only(
        ROUTE,
        with(
            good(),
            &json!({
                "responses": { "303": { "description": "" } },
                "parameters": [parameter("query", "code", false, &text)],
            }),
        ),
    );
    assert_eq!(found.parameters, []);
}

#[test]
fn parameters_follow_the_path_and_then_the_query() {
    let mut ids = parameter(
        "query",
        "ids",
        true,
        &json!({ "type": "array", "items": reference("PageId") }),
    );
    ids["explode"] = false.into();
    let id = reference("PageId");
    let changes = json!({
        "parameters": [
            parameter("path", "child_id", true, &id),
            ids,
            parameter("query", "after", false, &id),
            parameter("path", "page_id", true, &id),
        ],
    });
    let found = only(
        "put /api/pages/{page_id}/children/{child_id}",
        with(good(), &changes),
    );
    let parameters = found.parameters.iter();
    let parameters: Vec<_> = parameters
        .map(|it| (it.name.as_str(), it.place, it.required))
        .collect();
    assert_eq!(
        parameters,
        [
            ("page_id", Place::Path, true),
            ("child_id", Place::Path, true),
            ("ids", Place::Query, true),
            ("after", Place::Query, false),
        ]
    );
    assert!(matches!(&found.parameters[2].value, Named::List(schema) if schema.name() == "PageId"));
}

fn part_of(fields: &Value, name: &str) -> Shape {
    let types = json!({ "Part": { "type": "object", "properties": fields } });
    let operation = with(
        good(),
        &json!({
            "operationId": "list_pages", "x-effect": null, "requestBody": null,
            "parameters": [parameter("query", name, false, &reference("PageId"))],
            "responses": answers(&reference("Part")),
        }),
    );
    let catalog = read("get /api/pages", operation, &types).unwrap();
    let Answer::Json(shape) = &catalog.operations()[0].answer else {
        panic!("{catalog:?}");
    };
    shape.clone()
}

#[test]
fn a_list_with_a_next_and_a_way_to_send_it_is_a_part() {
    let list = json!({ "type": "array", "items": reference("Page") });
    let next = json!({ "oneOf": [{ "type": "null" }, reference("PageId")] });
    for name in ["before", "after"] {
        let found = part_of(&json!({ "pages": list, "next": next }), name);
        let Shape::Part {
            whole,
            items,
            next,
            parameter,
        } = found
        else {
            panic!("{found:?}");
        };
        assert_eq!(whole.name(), "Part");
        assert_eq!(
            (items.as_str(), next.as_str(), parameter.as_str()),
            ("pages", "next", name)
        );
    }
    for (fields, name) in [
        (json!({ "pages": list, "next": next }), "from"),
        (json!({ "pages": list }), "after"),
        (json!({ "next": next }), "after"),
        (
            json!({ "pages": list, "more": list, "next": next }),
            "after",
        ),
    ] {
        assert!(
            matches!(part_of(&fields, name), Shape::One(_)),
            "{fields} {name}"
        );
    }
}

/// What it takes is not looked at: a form has no type of ours.
#[test]
fn a_route_for_a_provider_is_left_out() {
    let form = json!({ "application/x-www-form-urlencoded": { "schema": { "type": "object" } } });
    let form = json!({ "requestBody": { "content": form, "required": true } });
    let of = |audience: &str| {
        let operation = with(
            with(good(), &form),
            &json!({ "x-audience": audience, "x-token": null }),
        );
        read(ROUTE, operation, &json!({}))
    };
    assert_eq!(of("provider").unwrap().operations(), []);
    of("public").unwrap_err();
}

#[test]
fn how_a_route_is_a_tool_follows_from_it() {
    let tool = |changes: Value| only(ROUTE, with(good(), &changes)).tool;
    let bytes = json!({ "application/octet-stream": {} });
    let answer = |status: &str| json!({ status: { "description": "" } });
    let off = Exposure::Off;
    for (changes, want) in [
        (json!({ "x-mcp": "core" }), Exposure::Core),
        (json!({ "x-effect": "read" }), Exposure::Listed),
        (json!({ "x-effect": "add" }), Exposure::Listed),
        (json!({ "x-effect": "share" }), Exposure::ByName),
        (json!({ "x-effect": "destroy" }), Exposure::ByName),
        (json!({ "x-token": "none" }), off(Reason::RefusesTokens)),
        (
            json!({ "x-token": null, "x-audience": "public" }),
            off(Reason::NeedsNoToken),
        ),
        (json!({ "responses": answer("101") }), off(Reason::Socket)),
        (json!({ "responses": answer("303") }), off(Reason::Redirect)),
        (
            json!({ "requestBody": { "content": bytes, "required": true } }),
            off(Reason::Bytes),
        ),
        (
            json!({ "responses": { "200": { "description": "", "content": bytes } } }),
            off(Reason::Bytes),
        ),
    ] {
        assert_eq!(tool(changes.clone()), want, "{changes}");
    }
}

/// Each change to a good route, and the only thing that is said about it.
#[test]
fn whatever_cannot_be_described_is_refused() {
    let id = parameter("path", "page_id", true, &reference("PageId"));
    let inline = json!({ "type": "object", "properties": {} });
    let page = content(&reference("Page"));
    let ids = json!({ "type": "array", "items": reference("PageId") });
    let ok = json!({ "description": "", "content": page });
    let cases = [
        ("responses", json!({}), "documents no success"),
        ("responses", json!({ "404": ok }), "documents no success"),
        (
            "responses",
            answers(&inline),
            "200: the schema has no name of its own",
        ),
        (
            "responses",
            answers(&json!({ "type": "array", "items": inline })),
            "200: the schema has no name of its own",
        ),
        (
            "responses",
            answers(&json!({ "type": ["array", "null"], "items": reference("Page") })),
            "200: the schema has no name of its own",
        ),
        (
            "responses",
            json!({ "200": ok, "201": ok }),
            "both 200 and 201",
        ),
        (
            "responses",
            json!({ "200": ok, "204": { "description": "" } }),
            "both 200 and 204",
        ),
        (
            "responses",
            json!({ "200": { "description": "" } }),
            "200: needs one application/json",
        ),
        (
            "responses",
            json!({ "200": { "description": "", "content": { "text/plain": {} } } }),
            "200: needs one application/json",
        ),
        (
            "responses",
            json!({ "200": { "$ref": "#/components/responses/Page" } }),
            "200: is a reference",
        ),
        ("responses", json!({ "204": ok }), "a 204 has no body"),
        (
            "responses",
            answers(&reference("Nobody")),
            "200: #/components/schemas/Nobody is not a schema",
        ),
        (
            "responses",
            answers(&json!({ "$ref": "#/components/responses/Page" })),
            "200: #/components/responses/Page is not a schema",
        ),
        (
            "requestBody",
            json!({ "content": content(&inline), "required": true }),
            "the body: the schema has no name",
        ),
        (
            "requestBody",
            json!({ "content": content(&ids), "required": true }),
            "the body: the schema has no name",
        ),
        (
            "requestBody",
            json!({ "$ref": "#/components/requestBodies/Page" }),
            "the body: is a reference",
        ),
        (
            "requestBody",
            json!({ "content": page }),
            "the body is optional",
        ),
        (
            "requestBody",
            json!({ "content": { "text/csv": {} }, "required": true }),
            "the body: needs one application/json",
        ),
        ("parameters", json!([]), "{page_id} is not documented"),
        (
            "parameters",
            json!([id, { "$ref": "#/components/parameters/Page" }]),
            "a parameter: is a reference",
        ),
        (
            "parameters",
            json!([id, parameter("path", "user_id", true, &reference("PageId"))]),
            "user_id is not in the path",
        ),
        (
            "parameters",
            json!([
                id,
                parameter("query", "limit", true, &json!({ "type": "integer" }))
            ]),
            "limit: the schema has no name",
        ),
        (
            "parameters",
            json!([
                id,
                parameter("header", "x-trace", true, &reference("PageId"))
            ]),
            "x-trace is not in the path or the query",
        ),
        (
            "parameters",
            json!([id, parameter("query", "ids", true, &ids)]),
            "ids: a list goes in the query, with commas",
        ),
        ("tags", json!(null), "needs exactly one tag"),
        ("tags", json!(["pages", "spaces"]), "needs exactly one tag"),
        ("tags", json!(["My pages"]), "needs exactly one tag"),
    ];
    for (key, replacement, want) in cases {
        let found = complaints(&json!({ key: replacement }), &json!({}));
        let [message] = found.as_slice() else {
            panic!("{key} {replacement}: {found:?}");
        };
        assert!(
            message.starts_with("PUT /api/pages/{page_id}: "),
            "{message}"
        );
        assert!(message.contains(want), "wanted {want:?} in {message:?}");
    }
}

#[test]
fn a_method_that_no_client_sends_is_refused() {
    let operation = with(good(), &json!({ "requestBody": null }));
    let problems = read("options /api/pages/{page_id}", operation, &json!({})).unwrap_err();
    let said: Vec<_> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        ["OPTIONS /api/pages/{page_id}: no program can send this method"]
    );
}

#[test]
fn a_type_that_mentions_an_unknown_one_is_refused() {
    let types = json!({ "Page": { "type": "array", "items": reference("Nobody") } });
    let found = complaints(&json!({}), &types);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("Page: "), "{found:?}");
    assert!(found[0].contains("Nobody is not a schema"), "{found:?}");
}

/// An author who sees one problem at a time runs `gen` ten times.
#[test]
fn everything_that_is_wrong_is_said_at_once() {
    let bad = json!({
        "operationId": "page", "summary": "One. Two.", "x-effect": null, "tags": [],
        "responses": {}, "requestBody": { "content": {} }, "parameters": [],
    });
    let other = with(
        good(),
        &json!({ "operationId": "set_page", "x-audience": null }),
    );
    let document = document(
        &[
            (ROUTE, with(good(), &bad)),
            ("post /api/pages/{page_id}", other),
        ],
        &json!({}),
    );
    let problems = Catalog::read(&document).unwrap_err();
    assert_eq!(problems.iter().count(), 8, "{problems}");
    assert!(
        problems
            .to_string()
            .contains("\n  POST /api/pages/{page_id}: needs `x-audience`")
    );
}
