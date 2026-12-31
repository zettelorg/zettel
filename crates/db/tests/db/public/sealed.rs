//! What is kept of the address of a public link lets anybody in, sealed or not, if they have the secret key of the
//! server where it is sealed. So it is read and written in one file, and leaves the crate by two functions. Rust cannot hold everybody to
//! that: whoever has the pool can write a statement. So this reads the sources.

use anyhow::Result;

use crate::doors::sources;

/// The one file that may name the columns.
const HOME: &str = "public/address.rs";

#[test]
fn what_is_kept_of_an_address_is_named_in_one_file() -> Result<()> {
    let mut named = Vec::new();
    for (name, code) in sources()? {
        if code.contains("address_sealed") || code.contains("address_plain") {
            named.push(name);
        }
    }
    assert_eq!(named, [HOME]);
    Ok(())
}

/// A statement that takes every column of a link would take this one too.
#[test]
fn no_statement_reads_every_column_of_a_link() -> Result<()> {
    for (name, code) in sources()? {
        let flat = code.split_whitespace().collect::<Vec<_>>().join(" ");
        for all in [
            "public_links.*",
            "l.*",
            "to_jsonb(l)",
            "row_to_json(l)",
            "SELECT * FROM public_links",
            "RETURNING *",
        ] {
            assert!(!flat.contains(all), "{name} has `{all}`");
        }
    }
    Ok(())
}

/// Two functions give it out: the one for the route that shows an address again, as an `AskedAddress`, and the one
/// for `zettel verify`, as a `StoredAddress`. Nothing else makes one, and it cannot be written to a client.
#[test]
fn a_kept_address_leaves_by_two_functions() -> Result<()> {
    let sources = sources()?;
    let home = sources.iter().find(|(name, _)| name == HOME);
    let (_, home) = home.expect("the file is there");
    let gives: Vec<&str> = home
        .split("pub async fn ")
        .skip(1)
        .filter(|text| {
            let end = text.find('{').unwrap_or(text.len());
            let given = text[..end].rsplit_once("->").unwrap_or_default().1;
            let sealed = [
                "AskedAddress",
                "StoredAddress",
                "InspectedAddresses",
                "KeptAddress",
                "SealedAddress",
            ];
            sealed.iter().any(|sealed| given.contains(sealed))
        })
        .map(|text| text.split('(').next().unwrap_or_default())
        .collect();
    assert_eq!(
        gives,
        ["show_public_link_address", "inspect_link_addresses"]
    );
    assert!(!home.contains("Serialize"), "it can be written down");
    for (name, code) in &sources {
        if name != HOME && name != "public/mod.rs" {
            for made in [
                "AskedAddress",
                "StoredAddress",
                "KeptAddress",
                "SealedAddress",
            ] {
                assert!(!code.contains(made), "{name} has a {made}");
            }
        }
    }
    Ok(())
}
