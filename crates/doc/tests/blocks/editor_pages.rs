//! Pages as the editor in the browser writes them. Its own tests keep these files, each with the bytes of
//! a document and the blocks that have to be read from it.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use zettel_api::Block;
use zettel_doc::blocks::{read, replace};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::schema::engine_config;

const PAGES: [(&str, &str); 3] = [
    (
        "every block",
        include_str!("../../../../web/src/editor/contract/editor-every-block.json"),
    ),
    (
        "inline",
        include_str!("../../../../web/src/editor/contract/editor-inline.json"),
    ),
    (
        "edited by two people",
        include_str!("../../../../web/src/editor/contract/editor-edited.json"),
    ),
];

#[test]
fn what_the_editor_writes_is_read_as_it_was_meant() {
    for (name, page) in PAGES {
        let page: Value = serde_json::from_str(page).unwrap();
        let expected: Vec<Block> = serde_json::from_value(page["blocks"].clone()).unwrap();
        let update = BASE64_STANDARD
            .decode(page["update"].as_str().unwrap())
            .unwrap();
        let stored = Stored {
            snapshot: Some(&update),
            log: Vec::new(),
        };
        let document = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
        let tree = document.tree().unwrap();
        assert_eq!(read(&tree), expected, "{name}");
        // And written back, it changes nothing.
        assert_eq!(replace(&tree, &expected).unwrap(), [], "{name}");
    }
}
