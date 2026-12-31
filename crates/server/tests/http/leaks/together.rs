//! What is done to two pages at once, asked for by anybody. A refusal of such a request says which page or name it is
//! about, and so it repeats what was sent.

use axum::http::Method;
use serde_json::json;

use super::known::{Known, ids_in, marks};
use super::people::Caller;
use super::steps::{Gain, Step, Steps, level_at};
use super::truth::{EDIT, FULL, Truth};

/// What an answer may repeat of a request about several things, or about a value: that is nothing new to whoever has sent it.
pub(super) fn repeated(step: &Step) -> Known {
    let names_several = matches!(
        step.what,
        "move two"
            | "restore two"
            | "restore two elsewhere"
            | "tag two"
            | "trash two"
            | "set a value"
            | "make a row"
            | "drag a row"
    );
    if !names_several {
        return Known::default();
    }
    let body = step.body.to_string();
    Known {
        ids: ids_in(&body),
        marks: marks(&body),
    }
}

impl Steps {
    /// Two pages are moved, tagged or taken out of the trash. The second one can be any, also one that the caller may not
    /// even know of.
    pub(super) fn on_several<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(8);
        let is_in_trash = matches!(what, 2 | 3);
        let fits = |page: &super::truth::Page| page.trash_root.is_some() == is_in_trash;
        let page = self.page(truth, fits)?;
        let other = if self.chance.one_in(4) {
            self.page(truth, |_| true)?
        } else {
            self.page(truth, fits)?
        };
        let page_ids = json!([page.id, other.id]);
        let may = |it: &Caller| truth.on_page(it, page) >= EDIT && truth.on_page(it, other) >= EDIT;
        let post = Method::POST;
        if matches!(what, 4 | 5) {
            let caller = self.caller(callers, may);
            let tag = self.tag(truth, caller)?;
            // The name of one of another workspace would be that of a new tag.
            if tag.workspace != self.workspace {
                return None;
            }
            let body = json!({ "page_ids": page_ids, "add": [tag.name] });
            let step = self.step("tag two", post, "/pages/tags", body, Gain::Nobody);
            return Some((caller, step));
        }
        if what == 2 {
            let caller = self.caller(callers, may);
            let body = json!({ "page_ids": page_ids });
            let step = self.step("restore two", post, "/pages/restore", body, Gain::Nobody);
            return Some((caller, step));
        }
        let (mut body, place) = self.place(truth)?;
        // Most places have other readers, and only full access to both pages lets somebody choose one of those. Mostly there is
        // somebody who can: what never succeeds proves nothing about what comes of it.
        let least = if self.chance.one_in(3) { EDIT } else { FULL };
        let may = |it: &Caller| {
            let on_both = truth.on_page(it, page).min(truth.on_page(it, other));
            on_both >= least && level_at(truth, it, place) >= EDIT
        };
        let caller = self.caller(callers, may);
        let (consent, gain) = self.consent();
        body["page_ids"] = page_ids;
        body["access_change"] = consent.into();
        let (what, rest) = if is_in_trash {
            ("restore two elsewhere", "/pages/restore")
        } else {
            ("move two", "/pages/move")
        };
        Some((caller, self.step(what, post, rest, body, gain)))
    }
}
