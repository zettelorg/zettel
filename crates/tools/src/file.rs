//! Files in the arguments of a tool: by their address, or as they are. JSON has no bytes, so a program writes those as
//! base64, and the route gets the file itself.
//!
//! The API has a route for each of the two. A model has one tool: which way a file comes is not worth a choice between
//! tools, and the arguments beside it are the same.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zettel_api::{FileContent, FileSource};
use zettel_ops::{Body, Operation, Schemas};

use crate::JsonObject;
use crate::failure::Failure;

/// The route that is sent a file, whose tool this is about, and the one that fetches it.
pub(crate) const UPLOAD: &str = "upload_file";
pub(crate) const FETCH: &str = "fetch_file";

/// The type of every address that this server asks for somebody.
const WEB_ADDRESS: &str = "WebLink";

/// Whether a call can make this server ask an address that the caller chooses: whether what the route is sent can have one
/// in it, however deep.
pub(crate) fn asks_the_web(route: &Operation, schemas: &Schemas) -> bool {
    match &route.body {
        Body::Json(sent) => {
            let mut types = schemas.reachable(sent).into_iter();
            types.any(|found| found.name() == WEB_ADDRESS)
        }
        Body::None | Body::Bytes => false,
    }
}

/// The argument that has the file.
pub(crate) const CONTENT: &str = "content";

/// The argument that has its address instead, as the body of [`FETCH`] calls it.
pub(crate) const URL: &str = "url";

/// What the file is called.
pub(crate) const NAME: &str = "name";

/// The argument that says whether the page shows the file, which both routes have.
pub(crate) const SHOW: &str = "show";

/// The largest file, in KiB.
const MOST_KIB: usize = FileContent::MAX_BYTES >> 10;

pub(crate) fn argument() -> Value {
    json!({
        "type": "string",
        "maxLength": FileContent::MAX_CHARS,
        "description": format!("Base64, up to {MOST_KIB} KiB, if it has no address"),
    })
}

/// A model that puts a file on a page wants it to be seen, so it has to say if not.
pub(crate) fn show() -> Value {
    json!({
        "type": "boolean",
        "description": "`false` only stores it",
    })
}

/// A file with an address has a name without being given one.
pub(crate) const ABOUT_NAME: &str = "Needed with `content`";

/// What the route says about its body is not how a tool takes it.
pub(crate) const ABOUT: &str = "The page shows it at its end. To have it elsewhere, use `files` of `write_page`. `still_fetching`: send the same again.";

/// Takes the one argument that says where the file comes from. That it is one of the two, and what each has to be, is said
/// where the API says it of the files that come with a text.
pub(crate) fn source(arguments: &mut JsonObject) -> Result<FileSource, Failure> {
    let url = take(arguments, URL)?;
    let content = take(arguments, CONTENT)?;
    let source = FileSource::read(url, content);
    source.map_err(|wrong| Failure::bad_request(wrong.message, wrong.field))
}

/// A program sends `null` for one that it leaves out.
fn take<T: DeserializeOwned>(arguments: &mut JsonObject, name: &str) -> Result<Option<T>, Failure> {
    let given = arguments.remove(name).unwrap_or_default();
    serde_json::from_value(given)
        .map_err(|error| Failure::bad_request(format!("`{name}`: {error}"), name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_comes_in_one_way() {
        let source = |arguments: Value| source(&mut arguments.as_object().unwrap().clone());
        let address = json!("https://example.org/a.png");
        let url = serde_json::from_value(address.clone()).unwrap();
        assert_eq!(
            source(json!({ "url": address, "content": null })).unwrap(),
            FileSource::Web(url)
        );
        let content = FileContent::try_from(b"hi".to_vec()).unwrap();
        assert_eq!(
            source(json!({ "content": "aGk=" })).unwrap(),
            FileSource::Content(content)
        );
        for (wrong, field) in [
            (json!({}), URL),
            (json!({ "url": null, "content": null }), URL),
            (json!({ "url": "example.org/a.png" }), URL),
            (json!({ "url": address, "content": "aGk=" }), CONTENT),
            (json!({ "content": "not a file!" }), CONTENT),
        ] {
            let failure = source(wrong.clone()).unwrap_err();
            let told = (failure.code(), failure.field());
            assert_eq!(told, ("bad_request", Some(field)), "{wrong}");
        }
    }
}
