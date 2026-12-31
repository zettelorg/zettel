//! A stored text is read by whoever has a share of the memory for it. `content/share.rs` holds each request to that, and
//! Rust cannot hold the others to it: whoever has the database can ask. So this reads the sources of the server, and has a
//! list of each file that asks for the text of a page or of a version. Adding a line is a decision that a review sees.

use std::collections::BTreeSet;

use super::sources;

/// The questions whose answer is a whole text.
const ASKS: [&str; 5] = [
    ".projected_body(",
    ".version_text(",
    ".read_body(",
    ".visited_blocks(",
    ".last_good(",
];

#[test]
fn a_text_is_read_in_the_places_of_the_list() {
    let sources = sources();
    let asks = |code: &str| {
        let lines = code.lines();
        let mut code = lines.filter(|line| !line.trim_start().starts_with("//"));
        code.any(|line| ASKS.iter().any(|ask| line.contains(ask)))
    };
    let of_the_server = sources
        .iter()
        .filter(|(name, _)| name.starts_with("server/"));
    let found = of_the_server.filter(|(_, code)| asks(code));
    let found: BTreeSet<&str> = found.map(|(name, _)| name.as_str()).collect();
    let listed = BTreeSet::from([
        // The place, for every request: with a claim, and no longer than that is enough for.
        "server/src/content/share.rs",
        // What is left of a damaged page. How long that is turns out only when it is put together, so nobody can have a claim
        // for it: one person after the other looks at one, on the whole server (`recovering`).
        "server/src/content/recovery.rs",
        // For the work in the background, which claims a job first (`read_in_turn`), and the store that it asks.
        "server/src/collab/settle.rs",
        "server/src/collab/store.rs",
    ]);
    assert_eq!(found, listed);
}
