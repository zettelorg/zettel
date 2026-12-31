//! How the states of an import are written.

use serde_json::json;

use super::*;

#[test]
fn a_state_is_named_beside_what_belongs_to_it() {
    let page_id = PageId::generate();
    for (state, written) in [
        (ImportItemState::Pending, json!({ "is": "pending" })),
        (
            ImportItemState::Imported { page_id },
            json!({ "is": "imported", "page_id": page_id }),
        ),
        (
            ImportItemState::Skipped {
                reason: ImportSkip::Script,
            },
            json!({ "is": "skipped", "reason": "script" }),
        ),
        (
            ImportItemState::Clone { of: ItemOrdinal(3) },
            json!({ "is": "clone", "of": 3 }),
        ),
    ] {
        assert_eq!(serde_json::to_value(state).unwrap(), written);
        let read: ImportItemState = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(read, state);
        // Whoever wants to see only these asks with the same word.
        let word = written["is"].as_str().unwrap();
        assert!(ImportItemFilter::try_from(word).is_ok(), "{word}");
    }
}
