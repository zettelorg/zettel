//! A garden with two databases that chance has made: columns, options, values and views of every kind.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::UserId;

use super::archive::{Page, Property, TAG, id, option, page, property, view, zip};

/// Throws that are known before. When there are no more, each is the first of what there is to choose from.
pub(super) struct Dice<'a>(std::slice::Iter<'a, u32>);

impl<'a> Dice<'a> {
    pub(super) fn new(throws: &'a [u32]) -> Self {
        Self(throws.iter())
    }

    fn below(&mut self, sides: u32) -> u32 {
        self.0.next().copied().unwrap_or(0) % sides
    }

    fn one<T: Clone>(&mut self, of: &[T]) -> Option<T> {
        let sides = u32::try_from(of.len()).ok().filter(|sides| *sides > 0)?;
        of.get(self.below(sides) as usize).cloned()
    }

    fn is(&mut self) -> bool {
        self.below(2) == 1
    }

    /// Some of these, each at most once, in any order.
    fn some<T: Clone>(&mut self, of: &[T], most: u32) -> Vec<T> {
        let (mut rest, mut found) = (of.to_vec(), Vec::new());
        for _ in 0..self.below(most + 1) {
            if rest.is_empty() {
                break;
            }
            let at = self.below(u32::try_from(rest.len()).unwrap_or(1)) as usize;
            found.push(rest.remove(at));
        }
        found
    }
}

const KINDS: [&str; 9] = [
    "text",
    "select",
    "relation",
    "number",
    "checkbox",
    "date",
    "multi_select",
    "person",
    "url",
];
const COLORS: [&str; 4] = ["blue", "rose", "green", "grey"];

struct Garden<'a, 'b> {
    dice: &'a mut Dice<'b>,
    /// No two gardens name the same thing.
    from: u32,
    next: u32,
    importer: String,
    /// What a relation can lead to.
    pages: Vec<u32>,
}

fn kind(property: &Property) -> &str {
    property.json()["kind"].as_str().unwrap_or_default()
}

fn ids(of: &[Value]) -> Vec<Value> {
    of.iter().map(|it| it["id"].clone()).collect()
}

impl Garden<'_, '_> {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.from + self.next
    }

    fn property(&mut self, name: &str) -> Property {
        let kind = self.dice.one(&KINDS).unwrap_or("text");
        let property = property(self.id(), name, kind);
        if !kind.ends_with("select") {
            return property;
        }
        let options: Vec<Value> = (0..self.dice.below(5))
            .map(|nth| {
                let color = self.dice.one(&COLORS).unwrap_or("blue");
                option(self.id(), &format!("Option {nth}"), color)
            })
            .collect();
        property.options(&options)
    }

    fn options(property: &Property) -> Vec<Value> {
        let options = property.json().get("options").and_then(Value::as_array);
        options.cloned().unwrap_or_default()
    }

    /// Something of this kind that a page can have, if there is any.
    fn value(&mut self, property: &Property) -> Option<Value> {
        let options = Self::options(property);
        Some(match kind(property) {
            "text" => {
                json!({ "text": self.dice.one(&["Ask Ana", "a\nb", "é \"🍲\" \\", "true"])? })
            }
            "url" => {
                json!({ "url": self.dice.one(&["https://example.org/", "mailto:ana@example.org"])? })
            }
            "number" => json!({ "number": self.dice.one(&[0.0, -2.5, 1e12, 0.1])? }),
            "checkbox" => json!({ "ticked": true }),
            "date" => {
                json!({ "day": "2026-05-01", "last_day": self.dice.one(&[None, Some("2026-05-03")])? })
            }
            "select" => json!({ "option": self.dice.one(&options)? }),
            "multi_select" => {
                // An export has them in the order of the property.
                let mut some = self.dice.some(&options, 3);
                some.sort_by_key(|it| it["name"].to_string());
                (!some.is_empty()).then(|| json!({ "options": some }))?
            }
            // Nobody asks for it.
            "tags" => return None,
            "person" => json!({ "people": [{ "user_id": self.importer, "display_name": "Both" }] }),
            _ => {
                let pages = self.pages.clone();
                let some = self.dice.some(&pages, 3);
                let some = some.iter().map(|page| {
                    // The garden and the house are the databases.
                    let is_database = [2, 3].contains(&(page - self.from));
                    let kind = if is_database { "database" } else { "page" };
                    json!({ "id": id(*page), "title": title(*page, self.from), "icon": null, "kind": kind, "state": "live" })
                });
                let some: Vec<_> = some.collect();
                (!some.is_empty()).then(|| json!({ "pages": some, "has_hidden": false }))?
            }
        })
    }

    /// A page with values of some of these. `is_row`: with every other one as well, as a column without a value.
    fn with_values(&mut self, mut page: Page, properties: &[Property], is_row: bool) -> Page {
        for property in properties {
            if kind(property) == "tags" {
                // They are said beside the properties, and not among them.
                page = if self.dice.is() { page.tagged() } else { page };
                continue;
            }
            let value = match self.dice.is() {
                true => self.value(property),
                false => None,
            };
            page = match value {
                Some(value) => page.value(property, value),
                None if is_row => page.nothing(property),
                None => page,
            };
        }
        page
    }

    fn test(&mut self, columns: &[Property]) -> Option<Value> {
        if self.dice.below(5) == 4 {
            return Some(match self.dice.below(3) {
                0 => json!({ "field": "title", "is": "contains", "value": "seed" }),
                1 => {
                    json!({ "field": "created_by", "is": "any_of", "value": ["me", self.importer] })
                }
                _ => json!({ "field": "updated_at", "is": "after", "value": "today-7" }),
            });
        }
        let column = self.dice.one(columns)?;
        let options = ids(&Self::options(&column));
        let is_any = self.dice.is();
        let of_things = |some: Vec<Value>| match some.is_empty() {
            true => json!({ "is": if is_any { "filled" } else { "empty" } }),
            false => json!({ "is": if is_any { "any_of" } else { "none_of" }, "value": some }),
        };
        let mut test = match kind(&column) {
            "text" | "url" => {
                json!({ "is": if is_any { "contains" } else { "not" }, "value": "ana" })
            }
            "number" => json!({ "is": if is_any { "at_least" } else { "below" }, "value": 2.5 }),
            "checkbox" => json!({ "is": "exactly", "value": is_any }),
            "date" => match is_any {
                true => json!({ "is": "within", "value": "today/today+7" }),
                false => json!({ "is": "before", "value": "2026-05-01" }),
            },
            "select" | "multi_select" => of_things(self.dice.some(&options, 3)),
            "tags" => of_things(vec![json!(id(TAG))]),
            "person" => of_things(vec![json!("me"), json!(self.importer)]),
            _ => {
                let pages = self.pages.clone();
                let some = self.dice.some(&pages, 3).into_iter();
                of_things(some.map(|page| json!(id(page))).collect())
            }
        };
        test["property"] = column.json()["id"].clone();
        Some(test)
    }

    fn tests(&mut self, columns: &[Property]) -> Vec<Value> {
        (0..self.dice.below(4))
            .filter_map(|_| self.test(columns))
            .collect()
    }

    fn view(&mut self, columns: &[Property]) -> Value {
        let mut made = view(self.id(), &format!("View {}", self.dice.below(3)));
        let of = |wanted: &[&str]| -> Vec<Property> {
            let columns = columns.iter().filter(|it| wanted.contains(&kind(it)));
            columns.cloned().collect()
        };
        if let Some(by) = self.dice.one(&of(&["select", "person", "checkbox"])) {
            made["group_by"] = by.json()["id"].clone();
            let keys = match kind(&by) {
                "select" => ids(&Self::options(&by)),
                "person" => vec![json!(self.importer)],
                _ => vec![json!("true"), json!("false")],
            };
            let keys = [keys, vec![json!("none")]].concat();
            made["folded"] = json!(self.dice.some(&keys, 4));
            made["layout"] = json!(self.dice.one(&["table", "board"]));
        }
        if let Some(date) = self.dice.one(&of(&["date"])) {
            made["date_property"] = date.json()["id"].clone();
            if self.dice.is() {
                made["layout"] = json!("calendar");
            }
        }
        made["fits"] = json!(self.dice.one(&["all", "any"]));
        made["filters"] = json!(self.tests(columns));
        let groups = (0..self.dice.below(3)).map(|_| self.tests(columns));
        let groups = groups.filter(|tests| !tests.is_empty());
        let groups = groups.map(|tests| json!({ "fits": "any", "filters": tests }));
        made["filter_groups"] = groups.collect::<Vec<_>>().into();
        let sorted = of(&["text", "number", "checkbox", "date", "select", "url"]);
        let sorts = self.dice.some(&sorted, 2).into_iter();
        let sorts =
            sorts.map(|it| json!({ "property": it.json()["id"], "direction": "descending" }));
        let title = json!({ "field": "title", "direction": "ascending" });
        made["sorts"] = sorts.chain([title]).collect::<Vec<_>>().into();
        let all: Vec<Value> = columns.iter().map(|it| it.json()["id"].clone()).collect();
        made["column_order"] = json!(self.dice.some(&all, 8));
        made["hidden"] = json!(self.dice.some(&all, 3));
        let widths = self.dice.some(&all, 3).into_iter();
        let widths = widths.map(|column| json!({ "property": column, "width": 240 }));
        let title = json!({ "field": "title", "width": 40 });
        made["widths"] = widths.chain([title]).collect::<Vec<_>>().into();
        made
    }
}

/// Pages have the numbers from 1 on.
fn title(page: u32, from: u32) -> String {
    match page - from {
        1 => "Before".to_owned(),
        2 => "Garden".to_owned(),
        3 => "House".to_owned(),
        4 => "After".to_owned(),
        row => format!("Row {row}"),
    }
}

/// What becomes of the properties of databases that the export does not have: they are of the workspace, and each has a name of its
/// own.
fn settled(pages: &[Page], strays: &[(Property, String)]) -> Vec<Page> {
    let mut pages = pages.to_vec();
    for page in &mut pages {
        let properties = page.json["properties"].as_array_mut();
        for property in properties.into_iter().flatten() {
            let stray = strays
                .iter()
                .find(|(it, _)| it.json()["id"] == property["id"]);
            if let (Some((_, name)), Value::Object(property)) = (stray, property) {
                property.insert("name".to_owned(), json!(name));
                property.insert("home".to_owned(), json!("workspace"));
                property.shift_remove("database_id");
            }
        }
    }
    pages
}

/// What an export says of the pages that a relation names.
#[derive(Debug, Clone, Copy)]
pub(super) enum Related {
    /// Also whether each of them is a database.
    WithKinds,
    /// As all exports did up to 0.3.3.
    WithoutKinds,
}

fn without_kinds(pages: &mut [Page]) {
    for page in pages {
        let properties = page.json["properties"].as_array_mut();
        for property in properties.into_iter().flatten() {
            let related = property["value"]
                .get_mut("pages")
                .and_then(Value::as_array_mut);
            for page in related
                .into_iter()
                .flatten()
                .filter_map(Value::as_object_mut)
            {
                page.shift_remove("kind");
            }
        }
    }
}

/// The garden with this number, whose people are all this one. With what it is to be in another workspace.
pub(super) fn garden(
    dice: &mut Dice<'_>,
    (nth, importer): (u32, UserId),
    related: Related,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let from = nth * 1_000;
    let [before, garden, house, after] = [1, 2, 3, 4].map(|page| from + page);
    // First, while there are throws.
    let many_at = dice.one(&[None, Some(1), Some(2), Some(4)]).flatten();
    let rows = [dice.below(4), dice.below(4)];
    let of_garden: Vec<u32> = (0..rows[0]).map(|row| from + 10 + row).collect();
    let of_house: Vec<u32> = (0..rows[1]).map(|row| from + 20 + row).collect();
    let pages = [
        vec![before, garden, house, after],
        of_garden.clone(),
        of_house.clone(),
    ];
    let mut it = Garden {
        dice,
        from,
        next: 100,
        importer: importer.0.to_string(),
        pages: pages.concat(),
    };
    let tags = property(it.id(), "Tags", "tags");
    // Several properties of one name: of databases that the export does not have, and perhaps one of the workspace. Whatever
    // kind each of them is, whatever options it has, and wherever it is found first.
    let twin = format!("Twin {nth}");
    let old: Vec<Property> = (0..it.dice.below(3))
        .map(|gone| it.property(&twin).of(from + 900 + gone))
        .collect();
    let mut shared: Vec<Property> = (0..it.dice.below(4))
        .map(|number| it.property(&format!("Shared {nth} {number}")))
        .collect();
    if it.dice.is() {
        shared.push(it.property(&twin));
    }
    let mut own = Vec::new();
    for database in [garden, house] {
        let mut columns = Vec::new();
        for number in 0..it.dice.below(7) {
            let mut property = it.property(&format!("Own {number}")).of(database);
            // Each can offer the rows of the other, whichever comes first.
            if kind(&property) == "relation"
                && let Some(Some(target)) = it.dice.one(&[None, Some(garden), Some(house)])
            {
                property = property.relates_to(target);
            }
            columns.push(property);
        }
        own.push(columns);
    }
    let own_of_garden = own.first().cloned().unwrap_or_default();
    let anywhere = [old.clone(), own_of_garden, shared.clone()].concat();
    let mut pages = Vec::new();
    // It was a row once.
    let moved = page(before, None, &title(before, from));
    pages.push(it.with_values(moved, &anywhere, false));
    for (database, (own, rows)) in [garden, house]
        .into_iter()
        .zip(own.into_iter().zip([of_garden, of_house]))
    {
        let all = [own, shared.clone(), vec![tags.clone()]].concat();
        // Every one of its own is a column, and those of the workspace that it shows.
        let mut columns: Vec<Property> = Vec::new();
        for property in all {
            if property.json()["home"] == "database" || it.dice.is() {
                let at = it.dice.below(u32::try_from(columns.len())? + 1) as usize;
                columns.insert(at, property);
            }
        }
        let views: Vec<Value> = (0..=it.dice.below(3)).map(|_| it.view(&columns)).collect();
        pages.push(page(database, None, &title(database, from)).database(&columns, &views));
        for row in rows {
            let row = page(row, Some(database), &title(row, from));
            let row = it.with_values(row, &columns, true);
            pages.push(it.with_values(row, &old, false));
        }
    }
    let beside = page(after, None, &title(after, from));
    let beside = it.with_values(beside, &[old.clone(), shared.clone()].concat(), false);
    // So the workspace has the tag that the filters name.
    pages.push(beside.tagged());
    if let Some(at) = many_at {
        // So many that what comes before them is stored when what comes after them is not there yet.
        let at = pages.len().min(at);
        let many = (50..76).map(|number| page(from + number, None, &title(from + number, from)));
        pages.splice(at..at, many);
    }
    // Of what no page has a value of, and no database shows, an export knows nothing.
    let is_named = |property: &Property| {
        pages.iter().any(|page| {
            let has = page.json["properties"].as_array().into_iter().flatten();
            let columns = page.json["database"]["columns"].as_array();
            let shows = columns.into_iter().flatten();
            let is_it = |it: &Value| it["id"] == property.json()["id"];
            has.filter(|it| !it["value"].is_null()).any(is_it) || shows.into_iter().any(is_it)
        })
    };
    let before = shared.iter().filter(|it| it.json()["name"] == json!(twin));
    let before = before.filter(|it| is_named(it)).count();
    let strays = old.iter().filter(|it| is_named(it)).cloned().zip(before..);
    let strays = strays.map(|(property, others)| match others {
        0 => (property, twin.clone()),
        others => (property, format!("{twin} ({})", others + 1)),
    });
    let settled = settled(&pages, &strays.collect::<Vec<_>>());
    if let Related::WithoutKinds = related {
        without_kinds(&mut pages);
    }
    Ok((zip(pages)?, zip(settled)?))
}
