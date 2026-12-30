use serde_json::{Value, json};
use utoipa::PartialSchema as _;

use super::*;

const URL: &str = "https://example.org/a.png";

fn read(file: Value) -> Result<NewFile, &'static str> {
    let sent = serde_json::from_value::<SentFile>(file).unwrap();
    NewFile::try_from(sent).map_err(|wrong| wrong.field)
}

fn content(text: &str) -> Result<Vec<u8>, FileContentError> {
    FileContent::try_from(text.to_owned()).map(FileContent::into_bytes)
}

#[test]
fn base64_is_read_as_programs_write_it() {
    for text in ["aGVsbG8h", "aGVs\nbG8h\n", "aGVs\r\nbG8h"] {
        assert_eq!(content(text).unwrap(), b"hello!");
    }
    for text in ["aGk=", "aGk"] {
        assert_eq!(content(text).unwrap(), b"hi");
    }
    for wrong in ["data:text/plain;base64,aGk=", "a_-b", "not a file!", "a"] {
        let refused = content(wrong).unwrap_err();
        assert!(matches!(refused, FileContentError::NotBase64(_)), "{wrong}");
    }
}

#[test]
fn the_document_says_how_long_the_largest_file_is() {
    let largest = FileContent::try_from(vec![7; FileContent::MAX_BYTES]).unwrap();
    let text = String::from(largest.clone());
    assert_eq!(text.len(), FileContent::MAX_CHARS);
    assert_eq!(FileContent::try_from(text), Ok(largest));
    let more = FileContent::try_from(vec![7; FileContent::MAX_BYTES + 1]);
    assert_eq!(more, Err(FileContentError::TooLarge));
    let schema = serde_json::to_value(FileContent::schema()).unwrap();
    assert_eq!(schema["maxLength"], json!(FileContent::MAX_CHARS));
    // The words of the field say the same number.
    let field = serde_json::to_value(SentFile::schema()).unwrap();
    let said = field["properties"]["content"]["description"].to_string();
    let most = format!("{} KiB", FileContent::MAX_BYTES >> 10);
    assert!(said.contains(&most), "{said}");
}

#[test]
fn a_file_comes_in_one_way_and_has_a_name() {
    let name = FileName::try_from("a.txt".to_owned()).unwrap();
    let url = WebLink::try_from(URL.to_owned()).unwrap();
    let unnamed = NewFile::Web {
        url: url.clone(),
        name: None,
    };
    assert_eq!(
        read(json!({ "url": URL, "content": null, "name": null })),
        Ok(unnamed)
    );
    let named = NewFile::Web {
        url,
        name: Some(name.clone()),
    };
    assert_eq!(read(json!({ "url": URL, "name": "a.txt" })), Ok(named));
    let sent = NewFile::Content {
        content: FileContent::try_from(b"hi".to_vec()).unwrap(),
        name,
    };
    assert_eq!(
        read(json!({ "content": "aGk=", "name": "a.txt" })),
        Ok(sent)
    );
    for (wrong, field) in [
        (json!({}), "url"),
        (json!({ "name": "a.txt" }), "url"),
        (json!({ "url": null, "content": null }), "url"),
        (json!({ "url": URL, "content": "aGk=" }), "content"),
        (json!({ "content": "aGk=" }), "name"),
    ] {
        assert_eq!(read(wrong.clone()), Err(field), "{wrong}");
    }
}

#[test]
fn a_file_that_is_wrong_is_named_by_its_place() {
    let sent = |files: Value| serde_json::from_value::<Vec<SentFile>>(files).unwrap();
    let wrong = AndFiles::of((), sent(json!([{ "url": URL }, {}]))).unwrap_err();
    assert_eq!(wrong.field(), "files[1].url");
    let right = AndFiles::of((), sent(json!([{ "url": URL }, { "url": URL }]))).unwrap();
    assert_eq!(right.files.len(), 2);
}

/// Nobody wants the bytes of a file in a log.
#[test]
fn the_bytes_are_not_shown() {
    let content = FileContent::try_from(b"secret".to_vec()).unwrap();
    assert_eq!(format!("{content:?}"), "FileContent(6 bytes)");
}
