//! What a page has of properties comes with it, whatever else can be read of it, and without an id of the file.

use std::io::Cursor;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{BlockColor, ImportWarning as W, ItemOrdinal, ReportedLabels};
use zettel_db::imports::{ImportedColumn, ImportedProperties};

use super::super::super::source::Said;
use super::super::super::testing::{read, session};
use super::super::super::whole::{Bounds, NoPages, whole};
use super::{PLENTY, counts, entries, first, uuid, zipped};

/// A database with its row beside it, of which the first one says these too.
fn garden(change: impl Fn(&mut Value)) -> Result<Vec<u8>> {
    let status = json!({
        "id": uuid(20), "name": "Status", "kind": "select", "home": "database", "database_id": uuid(1),
        "options": [{ "id": uuid(30), "name": "Doing", "color": "blue" }],
    });
    let of = |property: &Value, value: Value| {
        let mut property = property.clone();
        property["value"] = value;
        property
    };
    let relation = json!({ "id": uuid(21), "name": "Goes with", "kind": "relation", "home": "workspace", "relates_to": uuid(1) });
    let view = json!({
        "id": uuid(40), "name": "Board", "layout": "board", "group_by": uuid(20), "date_property": null, "fits": "all",
        "filters": [
            { "property": uuid(20), "is": "any_of", "value": [uuid(30)] },
            { "property": uuid(21), "is": "any_of", "value": [uuid(2)] },
        ],
        "filter_groups": [{ "fits": "any", "filters": [{ "field": "title", "is": "filled" }] }],
        "sorts": [{ "property": uuid(20), "direction": "descending" }], "column_order": [uuid(21)], "hidden": [uuid(20)],
        "widths": [{ "property": uuid(21), "width": 300 }], "folded": [uuid(30), "none"], "version": uuid(41), "in_part": false,
    });
    let page = (json!([]), json!([]), json!([]));
    let mut entries = entries(&[page.clone(), page], &[]);
    for (name, json) in &mut entries {
        if *name == format!("zettel/pages/{}.json", uuid(1)) {
            let mut page: Value = serde_json::from_slice(json)?;
            page["database"] = json!({ "columns": [status, relation], "views": [view] });
            page["properties"] = json!([
                of(
                    &status,
                    json!({ "kind": "select", "option": { "id": uuid(30), "name": "Doing", "color": "blue" } })
                ),
                of(
                    &relation,
                    json!({ "kind": "relation", "has_hidden": false,
                    "pages": [{ "id": uuid(2), "title": "Page 2", "icon": null, "state": "live" }] })
                ),
            ]);
            // An export has the content last, and so nobody reads it to find out what the page is.
            if let Value::Object(fields) = &mut page {
                let content = fields.shift_remove("content");
                fields.extend(content.map(|content| ("content".to_owned(), content)));
            }
            change(&mut page);
            *json = page.to_string().into_bytes();
        }
    }
    zipped(entries)
}

fn parts(properties: &ImportedProperties) -> (usize, usize, usize) {
    let of = |count: fn(&zettel_db::imports::ImportedDatabase) -> usize| {
        properties.database.as_ref().map_or(0, count)
    };
    (
        of(|it| it.columns.len()),
        of(|it| it.views.len()),
        properties.values.len(),
    )
}

#[test]
fn nothing_of_a_database_has_an_id_of_the_file() -> Result<()> {
    let (whole, _) = first(garden(|_| {})?)?;
    let properties = &whole.parts.first().context("no page")?.extras.properties;
    assert_eq!(parts(properties), (2, 1, 2));
    assert_eq!(counts(&whole), []);
    let all = format!("{properties:?}");
    assert!(!all.contains("00000000-0000"), "{all}");
    Ok(())
}

/// A page whose text is damaged, or cannot be on a page, is a database all the same: its rows are the other pages.
#[test]
fn a_page_without_its_text_is_a_database_all_the_same() -> Result<()> {
    let damaged = garden(|page| page["content"] = json!({ "state": "damaged" }))?;
    let (page, _) = first(damaged)?;
    let properties = &page.parts.first().context("no page")?.extras.properties;
    assert_eq!(
        (parts(properties), counts(&page)),
        ((2, 1, 2), vec![(W::DamagedContent, 1)])
    );

    let mut session = session(garden(|_| {})?)?;
    let (export, beside) = session.split((PLENTY, true));
    let mut without = |said| -> Result<_, NoPages> {
        let (draft, extras) = export.without_content(ItemOrdinal(0), &[], (said, beside))?;
        Ok((
            draft.tally.counts(),
            parts(&extras.properties),
            extras.properties.database.is_some(),
        ))
    };
    assert_eq!(without(Said::Kept)?, (Vec::new(), (2, 1, 2), true));
    // It could be a property that cannot be stored. Then the pages below it are its rows, at least.
    let (told, found, is_database) = without(Said::Counted)?;
    assert_eq!((found, is_database), ((0, 0, 0), true));
    let told: Vec<_> = told.iter().map(|it| (it.warning, it.count)).collect();
    assert_eq!(told, [(W::PropertiesLeftOut, 5)]);
    Ok(())
}

/// A page that is too long for one goes on below it, and what it has of properties stays with the first.
#[test]
fn only_the_first_of_several_pages_has_the_properties() -> Result<()> {
    let line = json!({ "id": null, "indent": 0, "content": { "type": "paragraph", "text": [{ "type": "text", "text": "word", "marks": [] }] } });
    let zip = garden(|page| page["content"]["blocks"] = vec![line.clone(); 30_000].into())?;
    let mut session = session(zip)?;
    let bounds = Bounds {
        room: PLENTY,
        is_over: &|| false,
    };
    let whole = whole(&mut session, ItemOrdinal(0), &[], bounds)?;
    let found: Vec<_> = whole
        .parts
        .iter()
        .map(|part| parts(&part.extras.properties))
        .collect();
    assert_eq!(found, [(2, 1, 2), (0, 0, 0)]);
    Ok(())
}

/// A short file can name many things often. What there can be no more of is cut before anything is made of it, so nobody waits
/// while each of 400 filters looks for 100 options among 40,000.
#[test]
fn what_is_too_much_is_cut_before_it_is_translated() -> Result<()> {
    let zip = garden(|page| {
        let options = (0..40_000).map(|nth| json!({ "id": uuid(1_000_000 + nth), "name": format!("Option {nth}"), "color": "blue" }));
        page["database"]["columns"][0]["options"] = options.collect();
        let last: Vec<_> = (0..100).map(|nth| uuid(1_000_499 - nth)).collect();
        let test = json!({ "property": uuid(20), "is": "none_of", "value": last });
        let view = &mut page["database"]["views"][0];
        view["filters"] = vec![test.clone(); 30].into();
        view["filter_groups"] =
            vec![json!({ "fits": "any", "filters": vec![test; 37] }); 10].into();
        view["folded"] = json!([uuid(1_000_499), uuid(1_000_500)]);
    })?;
    let (whole, _) = first(zip)?;
    let properties = &whole.parts.first().context("no page")?.extras.properties;
    let database = properties.database.as_ref().context("no database")?;
    let view = database.views.first().context("no view")?;
    let groups: Vec<_> = view
        .setup
        .filter_groups
        .iter()
        .map(|group| group.filters.len())
        .collect();
    assert_eq!(
        (view.setup.filters.len(), groups, view.folded.len()),
        (30, vec![20], 1)
    );
    let options = database.columns.iter().map(|column| match column {
        ImportedColumn::Own(property) | ImportedColumn::Shared(property) => property.options.len(),
        ImportedColumn::Tags(_) => 0,
    });
    assert_eq!(options.collect::<Vec<_>>(), [500, 0]);
    assert_eq!(
        counts(&whole),
        // The options, 350 filters, and what was folded by an option that is not here.
        [(W::PropertiesLeftOut, 39_500), (W::ViewPartsLeftOut, 351)]
    );
    Ok(())
}

/// Nobody else says whether it comes along.
#[test]
fn a_tag_that_only_a_filter_names_is_offered() -> Result<()> {
    let zip = garden(|page| {
        page["tags"] = json!([uuid(50)]);
    })?;
    let mut archive = zip::ZipArchive::new(Cursor::new(zip))?;
    let mut entries = Vec::new();
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at)?;
        let name = entry.name()?.into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes)?;
        if name == "zettel/export.json" {
            let mut manifest: Value = serde_json::from_slice(&bytes)?;
            manifest["tags"] = json!([
                { "id": uuid(50), "name": "on a page", "color": "green" },
                { "id": uuid(51), "name": "in a filter", "color": "rose" },
            ]);
            bytes = manifest.to_string().into_bytes();
        }
        entries.push((name, bytes));
    }
    let ReportedLabels::Shown { tags } = read(zipped(entries)?)?.report.labels else {
        anyhow::bail!("no tags");
    };
    let tags: Vec<_> = tags
        .iter()
        .map(|tag| (tag.name.as_str(), tag.pages, tag.color))
        .collect();
    assert_eq!(
        tags,
        [
            ("on a page", 1, Some(BlockColor::Green)),
            ("in a filter", 0, Some(BlockColor::Rose))
        ]
    );
    Ok(())
}
