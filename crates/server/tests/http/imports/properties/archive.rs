//! Exports with properties that somebody has written by hand.

use std::io::{Cursor, Write as _};

use anyhow::Result;
use serde_json::{Value, json};

/// The one tag that an archive here knows, "garden", if anything in it names that.
pub(super) const TAG: u32 = 9_999_999;

pub(super) fn id(number: u32) -> String {
    format!("00000000-0000-7000-8000-{number:012}")
}

/// A property, as the API writes it.
#[derive(Debug, Clone)]
pub(super) struct Property(Value);

/// One of the workspace.
pub(super) fn property(number: u32, name: &str, kind: &str) -> Property {
    let mut property = json!({ "id": id(number), "name": name, "kind": kind, "home": "workspace" });
    if kind == "select" || kind == "multi_select" {
        property["options"] = json!([]);
    }
    Property(property)
}

pub(super) fn option(number: u32, name: &str, color: &str) -> Value {
    json!({ "id": id(number), "name": name, "color": color })
}

impl Property {
    /// It belongs to this database.
    pub(super) fn of(mut self, database: u32) -> Self {
        self.0["home"] = json!("database");
        self.0["database_id"] = json!(id(database));
        self
    }

    pub(super) fn options(mut self, options: &[Value]) -> Self {
        self.0["options"] = json!(options);
        self
    }

    pub(super) fn relates_to(mut self, page: u32) -> Self {
        self.0["relates_to"] = json!(id(page));
        self
    }

    pub(super) fn with(mut self, field: &str, value: Value) -> Self {
        self.0[field] = value;
        self
    }

    pub(super) fn json(&self) -> &Value {
        &self.0
    }
}

#[derive(Debug, Clone)]
pub(super) struct Page {
    number: u32,
    pub(super) json: Value,
}

/// An export has the content last: whoever wants to know what a page is reads no further.
pub(super) fn page(number: u32, parent: Option<u32>, title: &str) -> Page {
    let json = json!({
        "id": id(number), "path": format!("{number}.md"), "space_id": null, "parent_id": parent.map(id),
        "placement": { "at": "root" }, "position": null, "title": title, "other_names": [], "icon": null, "tags": [],
        "created_at": "2026-12-27T10:00:00Z", "updated_at": "2026-12-28T10:00:00Z", "files": [], "properties": [],
        "database": null, "content": { "state": "whole", "blocks": [] }, "threads": [],
    });
    Page { number, json }
}

impl Page {
    fn push(&mut self, property: Value) {
        if let Value::Array(properties) = &mut self.json["properties"] {
            properties.push(property);
        }
    }

    /// What it has of a property. The kind of the value is that of the property, if it does not say another.
    pub(super) fn value(mut self, property: &Property, mut value: Value) -> Self {
        if value.get("kind").is_none() {
            value["kind"] = property.0["kind"].clone();
        }
        self.push(property.clone().with("value", value).0);
        self
    }

    /// A column that it has nothing of.
    pub(super) fn nothing(mut self, property: &Property) -> Self {
        self.push(property.clone().with("value", Value::Null).0);
        self
    }

    /// Its text, as blocks.
    pub(super) fn says(mut self, blocks: &[Value]) -> Self {
        self.json["content"]["blocks"] = json!(blocks);
        self
    }

    pub(super) fn tagged(mut self) -> Self {
        self.json["tags"] = json!([id(TAG)]);
        self
    }

    pub(super) fn database(mut self, columns: &[Property], views: &[Value]) -> Self {
        let columns: Vec<_> = columns.iter().map(Property::json).collect();
        self.json["database"] = json!({ "columns": columns, "views": views });
        self
    }
}

/// A view that shows everything, for whoever changes something about it.
pub(super) fn view(number: u32, name: &str) -> Value {
    json!({
        "id": id(number), "name": name, "layout": "table", "group_by": null, "date_property": null, "fits": "all",
        "filters": [], "filter_groups": [], "sorts": [], "column_order": [], "hidden": [], "widths": [], "folded": [],
        "version": id(number), "in_part": false,
    })
}

/// These pages, in this order.
pub(super) fn zip(pages: Vec<Page>) -> Result<Vec<u8>> {
    let is_named = |page: &Page| page.json.to_string().contains(&id(TAG));
    let tag = json!({ "id": id(TAG), "name": "garden", "color": "green" });
    let tags: Vec<Value> = pages
        .iter()
        .any(is_named)
        .then_some(tag)
        .into_iter()
        .collect();
    let manifest = json!({
        "format": "zettel-export", "version": 1, "doc_schema_version": 5, "app_version": "0.0.0",
        "exported_at": "2026-12-27T10:00:00Z", "content": "markdown", "exported": { "what": "workspace" },
        "workspace": { "id": id(1), "name": "Elsewhere" }, "spaces": [],
        "tags": tags, "people": [],
        "counts": { "pages": 0, "files": 0, "file_bytes": 0 }, "left_out": [],
    });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut entry = |name: String, json: &Value| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(json.to_string().as_bytes())?;
        anyhow::Ok(())
    };
    for (nth, page) in pages.iter().enumerate() {
        let mut json = page.json.clone();
        json["position"] = json!(format!("b{nth:02}"));
        entry(format!("zettel/pages/{}.json", id(page.number)), &json)?;
    }
    entry("zettel/export.json".to_owned(), &manifest)?;
    Ok(zip.finish()?.into_inner())
}
