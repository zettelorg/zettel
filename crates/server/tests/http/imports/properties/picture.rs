//! What an export says of properties, with the names of things in the place of their ids.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

use crate::exports::Unpacked;

/// The page that everything of an import is under. It is a page of the next export like any other.
const ROOT: &str = "Imported from Zettel";

/// By the title of each page.
#[derive(Debug, PartialEq)]
pub(super) struct Picture(BTreeMap<String, Value>);

impl Picture {
    pub(super) fn page(&mut self, title: &str) -> Result<&mut Value> {
        let page = self.0.get_mut(title);
        page.with_context(|| format!("there is no page {title}"))
    }

    /// The first page that is another one there.
    pub(super) fn unlike(&self, expected: &Self) -> String {
        for (title, page) in &expected.0 {
            let found = self.0.get(title);
            if found != Some(page) {
                return format!("{title} is\n{found:?}\nand was\n{page:?}");
            }
        }
        format!("{:?} and {:?}", self.0.keys(), expected.0.keys())
    }
}

/// Lists of ids are in the order of the ids, which are others.
fn sort(list: &mut Value) {
    if let Value::Array(items) = list {
        items.sort_by_key(Value::to_string);
    }
}

/// What is another one each time, and says nothing.
fn plain(view: &mut Value) {
    if let Value::Object(view) = view {
        view.remove("id");
        view.remove("version");
    }
    let tests = |tests: &mut Value| {
        for test in tests.as_array_mut().into_iter().flatten() {
            if let Some(value) = test.get_mut("value") {
                sort(value);
            }
        }
    };
    tests(&mut view["filters"]);
    for group in view["filter_groups"].as_array_mut().into_iter().flatten() {
        tests(&mut group["filters"]);
    }
}

pub(super) fn picture(zip: &[u8]) -> Result<Picture> {
    let archive = Unpacked::read(zip)?;
    let records = archive.records()?;
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for tag in archive.manifest()?.tags {
        names.insert(tag.id.0.to_string(), format!("tag {}", tag.name.as_str()));
    }
    for record in records.values() {
        names.insert(
            record.id.0.to_string(),
            format!("page {}", record.title.as_str()),
        );
        let columns = record.database.iter().flat_map(|it| &it.columns);
        let columns = columns.map(|it| (it.id, &it.name, &it.options));
        let values = record.properties.iter();
        let values = values.map(|it| (it.id, &it.name, &it.options));
        for (id, name, options) in columns.chain(values) {
            names.insert(id.0.to_string(), format!("property {}", name.as_str()));
            for option in options.iter().flatten() {
                let name = format!("option {}", option.name.as_str());
                names.insert(option.id.0.to_string(), name);
            }
        }
    }
    let mut picture = BTreeMap::new();
    for record in records
        .values()
        .filter(|record| record.title.as_str() != ROOT)
    {
        let mut values = BTreeMap::new();
        for property in record.properties.iter().filter(|it| it.value.is_some()) {
            let mut said = json!(property);
            sort(&mut said["value"]["pages"]);
            values.insert(property.name.as_str(), said);
        }
        let mut below: Vec<_> = records.values().collect();
        below.retain(|page| page.parent_id == Some(record.id));
        below.sort_by_key(|page| page.position.clone());
        let rows: Vec<_> = below.iter().map(|page| page.title.as_str()).collect();
        let page = json!({ "values": values, "tags": record.tags, "database": record.database, "rows": rows });
        let text = page.to_string();
        let text = names
            .iter()
            .fold(text, |text, (id, name)| text.replace(id, name));
        let mut page: Value = serde_json::from_str(&text)?;
        for value in page["values"].as_object_mut().into_iter().flatten() {
            sort(&mut value.1["value"]["pages"]);
        }
        let views = page["database"].get_mut("views");
        views
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .for_each(plain);
        picture.insert(record.title.as_str().to_owned(), page);
    }
    Ok(Picture(picture))
}
