//! Files in the arguments of a tool: by their address, or as they are. JSON has no bytes, so a program writes those as
//! base64, and the route gets the file itself.
//!
//! The API has a route for each of the two. A model has one tool: which way a file comes is not worth a choice between
//! tools, and the arguments beside it are the same.

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde_json::{Value, json};

use crate::JsonObject;
use crate::failure::Failure;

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

/// The largest file, in KiB. It has to fit in one message, and a model writes every character of it.
const MOST_KIB: usize = 700;

/// The same as base64. Whoever takes the message has to take as much, and the other arguments beside it.
pub const MOST_CHARS_OF_A_FILE: usize = (MOST_KIB << 10).div_ceil(3) * 4;

/// Programs leave the signs at the end out as they like.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub(crate) fn argument() -> Value {
    json!({
        "type": "string",
        "maxLength": MOST_CHARS_OF_A_FILE,
        "description": format!("The file as base64, up to {MOST_KIB} KiB of it"),
    })
}

/// What the route says about its body is not how a tool takes it.
pub(crate) fn about() -> String {
    format!(
        "Here the file is one of two arguments. `url`: the address of a file on the web, of any size that this server takes. \
         The server fetches it itself, so prefer this. `content`: the file as base64, up to {MOST_KIB} KiB. The page shows the \
         file at its end at once. To have it elsewhere, send `show` as false and put the `markdown` of the answer into the \
         text with `write_page`. A large file, or one of several at once, can take longer than a call: then call again with the same arguments, which waits for it."
    )
}

/// Where a file comes from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Source {
    Content(Vec<u8>),
    /// It is what the definition of the tool says, and the route reads it.
    Address(Value),
}

/// Takes the one argument that says where the file comes from. A program sends `null` for one that it leaves out.
pub(crate) fn source(arguments: &mut JsonObject) -> Result<Source, Failure> {
    let mut take = |name| arguments.remove(name).filter(|it| !it.is_null());
    match (take(CONTENT), take(URL)) {
        (Some(content), None) => Ok(Source::Content(read(&content)?)),
        (None, Some(address)) => Ok(Source::Address(address)),
        (None, None) => {
            let message = "say which file: `url` with its address on the web, or `content` with the file as base64";
            Err(Failure::bad_request(message, URL))
        }
        (Some(_), Some(_)) => {
            let message = "`url` and `content` are two files: send one of them, and the other one with another call";
            Err(Failure::bad_request(message, CONTENT))
        }
    }
}

/// The bytes that were meant. Base64 is often broken into lines.
fn read(given: &Value) -> Result<Vec<u8>, Failure> {
    let text = given.as_str().unwrap_or_default();
    let mut text = text.as_bytes().to_vec();
    text.retain(|byte| !byte.is_ascii_whitespace());
    BASE64.decode(text).map_err(|error| {
        let message =
            format!("`content` is not the base64 of a file, without anything before it: {error}");
        Failure::bad_request(message, CONTENT)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read_as_programs_write_it() {
        for text in ["aGVsbG8h", "aGVs\nbG8h\n", "aGVs\r\nbG8h"] {
            assert_eq!(read(&json!(text)).unwrap(), b"hello!");
        }
        for text in ["aGk=", "aGk"] {
            assert_eq!(read(&json!(text)).unwrap(), b"hi");
        }
        for wrong in ["data:text/plain;base64,aGk=", "a_-b", "not a file!", "a"] {
            let failure = read(&json!(wrong)).unwrap_err();
            assert_eq!(
                (failure.code(), failure.field()),
                ("bad_request", Some(CONTENT))
            );
        }
    }

    #[test]
    fn a_file_comes_in_one_way() {
        let source = |arguments: Value| source(&mut arguments.as_object().unwrap().clone());
        let address = json!("https://example.org/a.png");
        assert_eq!(
            source(json!({ "url": address, "content": null })).unwrap(),
            Source::Address(address.clone())
        );
        assert_eq!(
            source(json!({ "content": "aGk=" })).unwrap(),
            Source::Content(b"hi".to_vec())
        );
        for (wrong, field) in [
            (json!({}), URL),
            (json!({ "url": null, "content": null }), URL),
            (json!({ "url": address, "content": "aGk=" }), CONTENT),
        ] {
            let failure = source(wrong.clone()).unwrap_err();
            let told = (failure.code(), failure.field());
            assert_eq!(told, ("bad_request", Some(field)), "{wrong}");
        }
    }

    #[test]
    fn the_largest_file_fits_in_its_argument() {
        let file = vec![7; MOST_KIB << 10];
        let text = BASE64.encode(&file);
        assert_eq!(text.len(), MOST_CHARS_OF_A_FILE);
        assert_eq!(read(&json!(text)).unwrap(), file);
    }
}
