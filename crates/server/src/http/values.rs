//! How much there is in JSON, before anything is made of it.
//!
//! A few bytes of JSON can become some hundred in memory: an empty list, a word that names a variant. What a request
//! takes goes by the number of its values and hardly by its length.

use zettel_api::ApiErrorCode;

use crate::app_error::AppError;

/// So many values a request may have that nobody claims memory for. The longest one that means something has five
/// bytes and more for each.
const MOST_VALUES: usize = 100_000;

/// The memory that one value takes at the peak, in a list that has just grown, and beside a second copy: whatever
/// has its kind in one of its fields is read once to find that. A test measures it.
const PER_VALUE: usize = 160;

/// About how many values there are, never less. Every one comes after one of these signs, except for the first of
/// all. Those in a text say nothing.
pub(crate) fn count_values(json: &[u8]) -> usize {
    let mut count = 1;
    let mut is_text = false;
    let mut is_escaped = false;
    for byte in json {
        if is_escaped {
            is_escaped = false;
        } else if is_text {
            is_escaped = *byte == b'\\';
            is_text = *byte != b'"';
        } else {
            is_text = *byte == b'"';
            count += usize::from(matches!(byte, b',' | b':' | b'[' | b'{'));
        }
    }
    count
}

/// The memory that it takes to read this, with the bytes themselves.
pub(crate) fn weigh_request(json: &[u8]) -> usize {
    3 * json.len() + count_values(json) * PER_VALUE
}

/// Turns away a request with more values than any that means something.
pub(crate) fn check_values(json: &[u8]) -> Result<(), AppError> {
    if count_values(json) > MOST_VALUES {
        let message = "there are too many values in this request";
        return Err(AppError::refused(ApiErrorCode::PayloadTooLarge, message));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_counted_and_texts_are_not_looked_into() {
        for (json, count) in [
            ("1", 1),
            ("[]", 2),
            ("[1,2]", 3),
            (r#"{"a":[1,{"b":null}]}"#, 7),
            (r#""[[[[,,,,""#, 1),
            (r#"["\"[[[\\",1]"#, 3),
        ] {
            assert_eq!(count_values(json.as_bytes()), count, "{json}");
        }
    }
}
