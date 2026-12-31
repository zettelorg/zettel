//! The address of a public link is kept, sealed on a server with a secret key, and is opened for one route: the one
//! that shows it again to a person with full access to its page. Rust cannot hold the rest of the server to that:
//! whatever has the `Db` can call the function that reads what is kept, and whatever has the `Vault` can open it. So this reads the
//! sources of everything that the server is made of, and has a list of each file that names one of those things.
//! Whoever adds a line decides that one more place may have an address.

use std::collections::{BTreeMap, BTreeSet};

use super::sources;

/// What a file has to name to read a kept address from the database, to hold one, to open one, or to make the
/// pair of a hash and what is kept beside it.
const NAMES: [&str; 8] = [
    "NewAddress::new",
    "show_public_link_address",
    "inspect_link_addresses",
    "StoredAddress",
    "SealedAddress",
    "KeptAddress",
    "InspectedAddresses",
    "Sealing::LinkAddresses",
];

/// The files that name one of [`NAMES`] in their code, each with what it names.
fn named() -> BTreeMap<String, BTreeSet<&'static str>> {
    let mut found = BTreeMap::new();
    for (file, code) in sources() {
        let lines = code.lines();
        let code: Vec<&str> = lines
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        let names = NAMES
            .iter()
            .filter(|name| code.iter().any(|line| line.contains(**name)));
        let names: BTreeSet<&str> = names.copied().collect();
        if !names.is_empty() {
            found.insert(file, names);
        }
    }
    found
}

#[test]
fn a_kept_address_is_read_and_opened_in_the_places_of_the_list() {
    let listed = BTreeMap::from([
        // The types, the statements and the two functions by which a kept address leaves the database.
        // `crates/db/tests/db/public/sealed.rs` holds that crate to this file.
        (
            "db/src/public/address.rs",
            vec![
                "InspectedAddresses",
                "KeptAddress",
                "SealedAddress",
                "StoredAddress",
                "inspect_link_addresses",
                "show_public_link_address",
            ],
        ),
        // It gives the types their names outside, and nothing else.
        (
            "db/src/public/mod.rs",
            vec![
                "InspectedAddresses",
                "KeptAddress",
                "SealedAddress",
                "StoredAddress",
            ],
        ),
        // The one place that makes an address, seals it and opens one: `Addresses`.
        (
            "server/src/public/address.rs",
            vec![
                "KeptAddress",
                "NewAddress::new",
                "SealedAddress",
                "Sealing::LinkAddresses",
                "StoredAddress",
            ],
        ),
        // The one route that shows an address again: `read_public_link_address`.
        (
            "server/src/public/manage.rs",
            vec!["show_public_link_address"],
        ),
        // What an old key of the server has sealed is sealed again with the present one. No address is told, and none is in the
        // log: it goes from the vault back into its row. The kind is named only for its place in the order.
        (
            "server/src/sealing.rs",
            vec![
                "Sealing::LinkAddresses",
                "StoredAddress",
                "inspect_link_addresses",
            ],
        ),
        // `zettel verify` asks whether each one opens, and tells no address.
        (
            "server/src/verify/addresses.rs",
            vec!["inspect_link_addresses"],
        ),
    ]);
    let listed: BTreeMap<String, BTreeSet<&str>> = listed
        .into_iter()
        .map(|(file, names)| (file.to_owned(), names.into_iter().collect()))
        .collect();
    assert_eq!(named(), listed);
}

/// What opens a kept address answers with a type that only the route for it takes apart.
#[test]
fn an_opened_address_is_taken_apart_by_its_route_alone() {
    let takes_apart = |code: &str| {
        let lines = code.lines();
        let mut code = lines.filter(|line| !line.trim_start().starts_with("//"));
        code.any(|line| line.contains("AskedAddress::Given"))
    };
    let sources = sources();
    let found = sources.iter().filter(|(_, code)| takes_apart(code));
    let found: BTreeSet<&str> = found.map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        found,
        BTreeSet::from(["db/src/public/address.rs", "server/src/public/manage.rs"])
    );
}
