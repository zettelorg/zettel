//! What stands at the top of a note of Markdown, and what its page is called by it.

use anyhow::{Context as _, Result};
use zettel_import::{Front, Written};

use crate::vault::open;

/// Programs write so where somebody has filled in nothing.
#[test]
fn nothing_is_no_word() -> Result<()> {
    for nothing in ["null", "Null", "NULL", "~", ""] {
        let top = format!("---\ntitle: {nothing}\ntags: {nothing}\naliases: {nothing}\n---\nx");
        let vault = open(&[("Trip.md", &top)])?;
        let page = vault.leaves().first().context("no page")?;
        assert_eq!(page.title.as_str(), "Trip", "{nothing}");
        assert!(
            page.tags.is_empty() && page.other_names.is_empty(),
            "{nothing}: {page:?}"
        );
    }
    let vault = open(&[("Trip.md", "---\ntitle: \"null\"\n---\nx")])?;
    assert_eq!(vault.leaves()[0].title.as_str(), "null");
    Ok(())
}

#[test]
fn the_name_of_the_file_has_room_beside_ten_aliases() -> Result<()> {
    let aliases: Vec<String> = (0..10).map(|at| format!("alias {at}")).collect();
    let top = format!(
        "---\ntitle: The trip\naliases: [{}]\n---\nx",
        aliases.join(", ")
    );
    let mut vault = open(&[("2026-01-05.md", &top)])?;
    let names = vault.leaves()[0].other_names.iter();
    let names: Vec<_> = names.map(|name| name.as_str().to_owned()).collect();
    assert_eq!(names.len(), 10);
    assert_eq!(names.last().map(String::as_str), Some("2026-01-05"));
    // The one that had no room is at the top of the page.
    let Some(Written::Note {
        front: Front::Properties(rest),
        ..
    }) = vault.written(0, 1 << 20)?
    else {
        anyhow::bail!("no properties");
    };
    assert_eq!(rest[0].value.texts(), aliases);
    Ok(())
}
