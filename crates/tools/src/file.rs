//! Files in the arguments of a tool: by their address, or as they are. JSON has no bytes, so a program writes those as
//! base64, and the route gets the file itself.
//!
//! The API has a route for each of the two. A model has one tool: which way a file comes is not worth a choice between
//! tools, and the arguments beside it are the same.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zettel_api::{FileContent, FileSource};

use crate::JsonObject;
use crate::failure::Failure;
use crate::input::Late;

/// The route that is sent a file, whose tool this is about, and the one that fetches it.
pub(crate) const UPLOAD: &str = "upload_file";
pub(crate) const FETCH: &str = "fetch_file";

/// The argument that has the file.
pub(crate) const CONTENT: &str = "content";

/// The argument that has its address instead, as the body of [`FETCH`] calls it.
pub(crate) const URL: &str = "url";

/// What the file is called.
pub(crate) const NAME: &str = "name";

/// The argument that says whether the page shows the file, which both routes have.
pub(crate) const SHOW: &str = "show";

/// The argument with the files that come with a text, each of which has a `url` or a `content` of its own.
const FILES: &str = "files";

/// The largest file, in KiB.
const MOST_KIB: usize = FileContent::MAX_BYTES >> 10;

pub(crate) fn argument() -> Value {
    json!({
        "type": "string",
        "maxLength": FileContent::MAX_CHARS,
        "description": format!("The file as base64, up to {MOST_KIB} KiB of it"),
    })
}

/// What the route says about its body is not how a tool takes it.
pub(crate) fn about() -> String {
    format!(
        "Here the file is one of two arguments. `url`: the address of a file on the web, of any size that this server takes. \
         The server fetches it itself, so prefer this. `content`: the file as base64, up to {MOST_KIB} KiB. The page shows the \
         file at its end at once. To have it elsewhere, send it with the text instead, as one of the `files` of `write_page` or \
         `create_page`. A large file, or one of several at once, can take longer than a call: then call again with the same arguments, which waits for it."
    )
}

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

/// What is true of a change when nobody knows what became of it, by whether it waits for files that the server fetches.
pub(crate) fn late(arguments: &JsonObject) -> Late {
    let files = arguments.get(FILES).and_then(Value::as_array);
    let is_fetched = |file: &Value| file.get(URL).is_some_and(|url| !url.is_null());
    if files.is_some_and(|files| files.iter().any(is_fetched)) {
        Late::WaitsForFiles
    } else {
        Late::MayBeMade
    }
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

    #[test]
    fn only_a_call_that_waits_for_another_server_is_not_sent_again() {
        let late = |arguments: Value| late(arguments.as_object().unwrap());
        let url = json!({ "url": "https://example.org/a.png", "content": null });
        let sent = json!({ "content": "aGk=", "name": "a.txt", "url": null });
        for (arguments, expected) in [
            (json!({}), Late::MayBeMade),
            (json!({ "files": null }), Late::MayBeMade),
            (json!({ "files": [sent] }), Late::MayBeMade),
            (json!({ "files": [sent, url] }), Late::WaitsForFiles),
        ] {
            assert_eq!(late(arguments.clone()), expected, "{arguments}");
        }
    }
}
