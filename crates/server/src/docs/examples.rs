//! A body for each of the routes that programs send most to, as somebody would write it. `/api/docs` shows them, and fills
//! them in for whoever tries a route there.

/// The operation, and the JSON that is sent to it.
pub(super) const EXAMPLES: [(&str, &str); 11] = [
    (
        "create_page",
        r###"{
            "title": "Soup",
            "parent_page_id": "0192f3a4-5b6c-7d8e-9f00-112233445566",
            "markdown": "## Shopping\n\n- leeks\n- potatoes"
        }"###,
    ),
    ("change_page", r#"{ "title": "Leek soup", "icon": "🍲" }"#),
    (
        "write_page",
        r#"{ "mode": "append", "heading": "Shopping", "markdown": "- cream" }"#,
    ),
    (
        "move_page",
        r#"{ "parent_page_id": "0192f3a4-5b6c-7d8e-9f00-112233445566", "position": "first" }"#,
    ),
    ("restore_page", "{}"),
    (
        "trash_pages",
        r#"{ "page_ids": ["0192f3a4-5b6c-7d8e-9f00-112233445566"] }"#,
    ),
    (
        "search_pages",
        r#"{ "text": "leek soup", "sort": "edited_newest", "limit": 5 }"#,
    ),
    (
        "set_page_access",
        r#"{ "email": "bob@example.org", "level": "edit" }"#,
    ),
    ("create_tag", r#"{ "name": "Recipes" }"#),
    (
        "create_space",
        r#"{ "name": "Garden", "everyone": "edit" }"#,
    ),
    (
        "fetch_file",
        r#"{ "url": "https://example.org/leeks.jpg", "show": true }"#,
    ),
];

#[cfg(test)]
mod tests {
    use std::fmt::Display;

    use serde::de::DeserializeOwned;
    use utoipa::ToSchema;
    use zettel_api::{
        AndFiles, ChangePage, FetchFile, GrantWish, MarkdownWrite, MovePage, NewPage, NewSpace,
        NewTag, PageAndText, PageEdit, PageMove, PageRestore, SearchRequest, SetAccess, TrashPages,
        WriteMarkdown,
    };
    use zettel_ops::Body;

    use super::*;
    use crate::http::Documented;
    use crate::openapi::catalog;

    /// Reads `json` as the server reads a body of the type `Wire`, down to what the handler takes, and gives the name of
    /// that type in the document.
    fn read<Wire, Meant>(id: &str, json: &str) -> String
    where
        Wire: DeserializeOwned + ToSchema + TryInto<Meant, Error: Display>,
    {
        let operations = catalog().unwrap().operations();
        let operation = operations.iter().find(|it| it.id.as_str() == id).unwrap();
        let method = operation.method.to_string().parse().unwrap();
        let documented = Documented::at(&method, operation.path.as_str()).unwrap();
        let body: Wire = documented
            .read(json.as_bytes())
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        if let Err(wrong) = body.try_into() {
            panic!("{id}: {wrong}");
        }
        Wire::name().into_owned()
    }

    #[test]
    fn every_example_is_what_its_route_takes() {
        let read_as = |id: &str, json: &str| match id {
            "create_page" => read::<NewPage, AndFiles<PageAndText>>(id, json),
            "change_page" => read::<ChangePage, PageEdit>(id, json),
            "write_page" => read::<WriteMarkdown, AndFiles<MarkdownWrite>>(id, json),
            "move_page" => read::<MovePage, PageMove>(id, json),
            "restore_page" => read::<MovePage, PageRestore>(id, json),
            "trash_pages" => read::<TrashPages, TrashPages>(id, json),
            "search_pages" => read::<SearchRequest, SearchRequest>(id, json),
            "set_page_access" => read::<SetAccess, GrantWish>(id, json),
            "create_tag" => read::<NewTag, NewTag>(id, json),
            "create_space" => read::<NewSpace, NewSpace>(id, json),
            "fetch_file" => read::<FetchFile, FetchFile>(id, json),
            other => panic!("say which type {other} takes"),
        };
        for (id, json) in EXAMPLES {
            let operations = catalog().unwrap().operations();
            let operation = operations.iter().find(|it| it.id.as_str() == id).unwrap();
            let Body::Json(schema) = &operation.body else {
                panic!("{id} takes no JSON");
            };
            assert_eq!(read_as(id, json), schema.name(), "{id}");
        }
    }
}
