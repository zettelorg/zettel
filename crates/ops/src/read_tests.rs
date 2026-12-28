use serde_json::{Value, json};

use crate::testing::{
    ROUTE, answers, complaints, content, document, good, only, parameter, read, reference, with,
};
use crate::{
    Answer, Audience, Body, Bytes, Catalog, Effect, Exposure, Extent, Media, Method, Named,
    Operation, Place, Reason, Shape, TokenNeed,
};

#[test]
fn a_route_is_described_completely() {
    let mut responses = answers(&reference("Page"));
    for status in ["404", "409"] {
        responses[status] = json!({ "$ref": "#/components/responses/ApiError" });
    }
    let found = only(ROUTE, with(good(), &json!({ "responses": responses })));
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
    assert_eq!((found.effect, found.level), (Effect::Change, None));
    assert_eq!((found.status, found.refusals), (200, [404, 409].into()));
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
    assert_eq!(answer(bytes), Answer::Bytes(whole(Media::File)));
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
    let extent = Extent::WholeOrRange;
    let in_parts = Bytes {
        extent,
        ..whole(Media::File)
    };
    assert_eq!(found.answer, Answer::Bytes(in_parts));
    assert_eq!(found.tool, Exposure::Off(Reason::Bytes));

    for responses in [
        json!({ "206": bytes }),
        json!({ "200": page, "206": bytes }),
        json!({ "200": page, "206": page }),
        json!({ "200": bytes, "206": page }),
        json!({ "200": bytes, "206": { "description": "" } }),
        json!({ "204": { "description": "" }, "206": bytes }),
        json!({ "200": bytes, "206": { "description": "", "content": {
            "application/octet-stream": {}, "multipart/byteranges": {},
        } } }),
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

fn whole(media: Media) -> Bytes {
    let extent = Extent::Whole;
    Bytes { media, extent }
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
            parameter("path", "sub_page_id", true, &id),
            ids,
            parameter("query", "after", false, &id),
            parameter("path", "page_id", true, &id),
        ],
    });
    let found = only(
        "put /api/pages/{page_id}/children/{sub_page_id}",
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
            ("sub_page_id", Place::Path, true),
            ("ids", Place::Query, true),
            ("after", Place::Query, false),
        ]
    );
    assert!(matches!(&found.parameters[2].value, Named::List(schema) if schema.name() == "PageId"));
}

fn part_of(fields: &Value, name: &str) -> Result<Shape, String> {
    let types = json!({ "Part": { "type": "object", "properties": fields } });
    let operation = with(
        good(),
        &json!({
            "operationId": "list_pages", "x-effect": null, "requestBody": null,
            "parameters": [parameter("query", name, false, &reference("PageId"))],
            "responses": answers(&reference("Part")),
        }),
    );
    let catalog = read("get /api/pages", operation, &types).map_err(|it| it.to_string())?;
    let Answer::Json(shape) = &catalog.operations()[0].answer else {
        panic!("{catalog:?}");
    };
    Ok(shape.clone())
}

#[test]
fn a_list_with_a_next_and_a_way_to_send_it_is_a_part() {
    let list = json!({ "type": "array", "items": reference("Page") });
    let next = json!({ "oneOf": [{ "type": "null" }, reference("PageId")] });
    for name in ["before", "after"] {
        let found = part_of(&json!({ "pages": list, "next": next }), name).unwrap();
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
    let whole = part_of(&json!({ "pages": list }), "after").unwrap();
    assert!(matches!(whole, Shape::One(_)), "{whole:?}");
}

/// Otherwise a program would take the first part for everything.
#[test]
fn a_next_that_nobody_can_follow_is_refused() {
    let list = json!({ "type": "array", "items": reference("Page") });
    let next = json!({ "oneOf": [{ "type": "null" }, reference("PageId")] });
    let number = json!({ "type": ["integer", "null"] });
    for (fields, name) in [
        (json!({ "pages": list, "next": next }), "cursor"),
        (json!({ "pages": list, "next": number }), "after"),
        (json!({ "next": next }), "after"),
        (
            json!({ "pages": list, "more": list, "next": next }),
            "after",
        ),
    ] {
        let refused = part_of(&fields, name).unwrap_err();
        assert!(refused.contains("its answer has a `next`"), "{refused}");
    }
}

/// A search has more lists than one, and its body says where to go on.
#[test]
fn a_next_that_goes_back_in_the_body_is_no_part() {
    let list = json!({ "type": "array", "items": reference("Page") });
    let place = |of: &str| json!({ "oneOf": [{ "type": "null" }, reference(of)] });
    let search = |after: &Value| {
        let types = json!({
            "Found": { "type": "object", "properties": {
                "pages": list, "words": list, "next": place("Place"),
            } },
            "Search": { "type": "object", "properties": { "after": after } },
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
    let found = search(&place("Place")).unwrap();
    let answer = &found.operations()[0].answer;
    let is_whole = matches!(answer, Answer::Json(Shape::One(whole)) if whole.name() == "Found");
    assert!(is_whole, "{answer:?}");
    let refused = search(&place("Title")).unwrap_err();
    assert!(refused.contains("its answer has a `next`"), "{refused}");
}

/// What several methods of a path have in common may be written on the path.
#[test]
fn parameters_of_the_path_belong_to_each_route() {
    let without = with(good(), &json!({ "parameters": null }));
    let document = json!({
        "openapi": "3.1.0", "info": { "title": "t", "version": "1" },
        "components": { "schemas": {
            "Page": { "type": "object", "properties": {} },
            "PageEdit": { "type": "object", "properties": {} },
            "PageId": { "type": "string", "format": "uuid" },
        } },
        "paths": { "/api/pages/{page_id}": {
            "parameters": [parameter("path", "page_id", true, &reference("PageId"))],
            "put": without,
        } },
    });
    let catalog = Catalog::read(&serde_json::from_value(document).unwrap()).unwrap();
    let names = catalog.operations()[0]
        .parameters
        .iter()
        .map(|it| it.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["page_id"]);
}

/// What it takes is not looked at: a form has no type of ours. No other route gets away with that.
#[test]
fn the_route_for_a_provider_is_left_out() {
    let form = json!({ "application/x-www-form-urlencoded": { "schema": { "type": "object" } } });
    let providers = json!({
        "requestBody": { "content": form, "required": true }, "x-audience": "provider",
        "x-token": null, "parameters": null,
    });
    let providers = with(good(), &providers);
    let route = "post /api/auth/sso/{provider}/logout";
    let left = read(route, providers.clone(), &json!({})).unwrap();
    assert_eq!(left.operations(), []);

    let refused = read(ROUTE, providers, &json!({})).unwrap_err().to_string();
    assert!(
        refused.contains("is for the server of a sign-in provider"),
        "{refused}"
    );
}

#[test]
fn how_a_route_is_a_tool_follows_from_it() {
    let tool = |changes: Value| only(ROUTE, with(good(), &changes)).tool;
    let bytes = json!({ "application/octet-stream": {} });
    let answer = |status: &str| json!({ status: { "description": "" } });
    let off = Exposure::Off;
    for (changes, want) in [
        (json!({ "x-mcp": "core" }), Exposure::Core),
        (json!({ "x-effect": "add" }), Exposure::Listed),
        (json!({ "x-effect": "share" }), Exposure::ByName),
        (json!({ "x-effect": "destroy" }), Exposure::ByName),
        (json!({ "x-token": "full" }), Exposure::ByName),
        (
            json!({ "x-token": "admin", "x-effect": "add" }),
            Exposure::ByName,
        ),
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
            json!({ "200": ok, "303": { "description": "" } }),
            "both 200 and 303",
        ),
        (
            "responses",
            json!({ "101": { "description": "" }, "200": ok }),
            "both 101 and 200",
        ),
        ("responses", json!({ "2XX": ok }), "documents no success"),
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
            json!([
                id,
                parameter("path", "other_page_id", true, &reference("PageId"))
            ]),
            "other_page_id is not in the path",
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
        ("parameters", json!([id, id]), "page_id is there twice"),
        (
            "parameters",
            json!([
                id,
                parameter("query", "after", true, &reference("PageId")),
                parameter("query", "after", true, &reference("PageId")),
            ]),
            "after is there twice",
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
