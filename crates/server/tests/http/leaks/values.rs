//! Values, and the rows that have them, at random: each names a property, an option, a page or a person that whoever sends it
//! may know of or not.

use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::known::Known;
use super::people::Caller;
use super::properties::Choice;
use super::steps::{Gain, Step, Steps};
use super::truth::{EDIT, FULL, Truth};

/// A refusal of one of these lists the names of the properties and the options that there are, for whoever may know them.
pub(super) fn choices(truth: &Truth, caller: &Caller, step: &Step) -> Known {
    if matches!(step.what, "set a value" | "make a row" | "drag a row") {
        let known = truth.known(caller);
        return Known {
            marks: known.marks,
            ..Known::default()
        }
        .and(truth.properties.names_to_put_back(caller));
    }
    Known::default()
}

impl Steps {
    /// One property with a value that fits it, by its id or by its name.
    fn a_value(&mut self, truth: &Truth, callers: &[Caller]) -> Option<Value> {
        let property = self.chance.of(&truth.properties.properties)?;
        let of = |id: Uuid| {
            let all = truth.properties.options.iter();
            all.filter(move |option| option.property == id)
        };
        let options: Vec<_> = of(property.id).collect();
        let value = match property.kind.as_str() {
            "text" => json!(self.name("CELL")),
            "url" => json!(format!("https://example.org/{}", self.name("CELL"))),
            "number" => json!(self.chance.below(9)),
            "checkbox" => json!(self.chance.one_in(2)),
            "date" => json!("2026-05-01/2026-05-02"),
            "person" => json!([self.chance.of(callers)?.user]),
            // Also one that its author cannot open: that has to be refused as one that is not there.
            "relation" => json!([self.page(truth, |_| true)?.id]),
            _ => {
                let option = self.chance.of(&options)?;
                if self.chance.one_in(2) {
                    json!(option.name)
                } else {
                    json!(option.id)
                }
            }
        };
        let name = if self.chance.one_in(3) {
            property.name.clone()
        } else {
            property.id.to_string()
        };
        Some(json!({ name: value }))
    }

    /// A property or an option goes, or comes back. The log says so to admins, and names a column to nobody but its readers.
    fn on_a_property<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let property = self.chance.of(&truth.properties.properties)?;
        let workspace = self.workspace;
        let caller = self.caller(callers, |it| match property.home {
            Some(database) => truth
                .page(database)
                .is_some_and(|page| truth.on_page(it, page) == FULL),
            None => matches!(truth.role(workspace, it.user), Some("admin" | "owner")),
        });
        let mut at = format!("/properties/{}", property.id);
        let all = &truth.properties;
        let of_it = |option: &&Choice| option.property == property.id;
        let options: Vec<_> = all.options.iter().filter(of_it).collect();
        let scrapped: Vec<_> = all.scrapped.iter().filter(of_it).collect();
        let step = if property.is_deleted {
            at += "/restore";
            self.step(
                "restore a property",
                Method::POST,
                &at,
                Value::Null,
                Gain::Nobody,
            )
        } else if let Some(option) = self.chance.of(&scrapped) {
            at += &format!("/options/{}/restore", option.id);
            self.step(
                "restore an option",
                Method::POST,
                &at,
                Value::Null,
                Gain::Nobody,
            )
        } else if let Some(option) = self.chance.of(&options).filter(|_| self.chance.one_in(2)) {
            at += &format!("/options/{}", option.id);
            self.step(
                "delete an option",
                Method::DELETE,
                &at,
                Value::Null,
                Gain::Nobody,
            )
        } else {
            self.step(
                "delete a property",
                Method::DELETE,
                &at,
                Value::Null,
                Gain::Nobody,
            )
        };
        Some((caller, step))
    }

    pub(super) fn on_values<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(8);
        if what > 5 {
            return self.on_a_property(truth, callers);
        }
        let values = self.a_value(truth, callers)?;
        if what < 3 {
            let page = self.page(truth, |page| page.trash_root.is_none())?;
            let caller = self.caller(callers, |it| truth.on_page(it, page) >= EDIT);
            let at = format!("/pages/{}/properties", page.id);
            let body = json!({ "values": values });
            let step = self.step("set a value", Method::PATCH, &at, body, Gain::Nobody);
            return Some((caller, step));
        }
        let databases = truth.databases.live(truth, self.workspace);
        let database = *self.chance.of(&databases)?;
        let page = truth.page(database)?;
        let caller = self.caller(callers, |it| truth.on_page(it, page) >= EDIT);
        let at = format!("/databases/{database}/rows");
        if what == 3 {
            let body = json!({ "title": self.name("SECRET"), "values": values });
            let step = self.step("make a row", Method::POST, &at, body, Gain::Nobody);
            return Some((caller, step));
        }
        let rows =
            |page: &super::truth::Page| page.parent == Some(database) && page.trash_root.is_none();
        let row = self.page(truth, rows)?.id;
        let mut body = json!({ "position": self.chance.word(&["first", "last"]) });
        if self.chance.one_in(2) {
            body["values"] = values;
        }
        let at = format!("{at}/{row}");
        let step = self.step("drag a row", Method::PATCH, &at, body, Gain::Nobody);
        Some((caller, step))
    }
}
