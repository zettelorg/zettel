//! Files in the arguments of a tool. JSON has no bytes, so a program writes them as base64, and the route gets the file
//! itself.

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde_json::{Value, json};

use crate::failure::Failure;

/// The argument that has the file.
pub(crate) const CONTENT: &str = "content";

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
        "Here the file is the argument `content`, as base64, up to {MOST_KIB} KiB. A person can add a larger one in the \
         app. To show it on the page, add a line with `write_page`: `![what it shows](zettel:file/<id>)` for an image, \
         `[its name](zettel:file/<id>)` for any other."
    )
}

/// The bytes that were meant. Base64 is often broken into lines.
pub(crate) fn read(given: Option<Value>) -> Result<Vec<u8>, Failure> {
    let text = given.as_ref().and_then(Value::as_str).unwrap_or_default();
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
            assert_eq!(read(Some(json!(text))).unwrap(), b"hello!");
        }
        for text in ["aGk=", "aGk"] {
            assert_eq!(read(Some(json!(text))).unwrap(), b"hi");
        }
        for wrong in ["data:text/plain;base64,aGk=", "a_-b", "not a file!", "a"] {
            let failure = read(Some(json!(wrong))).unwrap_err();
            assert_eq!(
                (failure.code(), failure.field()),
                ("bad_request", Some(CONTENT))
            );
        }
    }

    #[test]
    fn the_largest_file_fits_in_its_argument() {
        let file = vec![7; MOST_KIB << 10];
        let text = BASE64.encode(&file);
        assert_eq!(text.len(), MOST_CHARS_OF_A_FILE);
        assert_eq!(read(Some(json!(text))).unwrap(), file);
    }
}
