//! What can happen in a workspace, at random, asked for by anybody.

use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use super::people::Caller;
use super::truth::{EDIT, FULL, Page, Space, Tag, Truth};

/// Numbers that look like chance, and are the same again for the same seed (xorshift).
#[derive(Debug)]
pub(super) struct Chance(u64);

impl Chance {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(104_729) | 1)
    }

    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        usize::try_from(self.0.checked_rem(count).unwrap_or(0)).unwrap_or(0)
    }

    pub(super) fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    pub(super) fn of<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        all.get(self.below(all.len()))
    }

    fn word(&mut self, words: &[&'static str]) -> &'static str {
        self.of(words).copied().unwrap_or_default()
    }
}

/// Who may see or do more after a change than before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gain {
    Nobody,
    /// Anybody, but only on pages that the caller has full access to.
    ByFullAccess,
    Only(Uuid),
}

/// A request.
#[derive(Debug, Clone)]
pub(super) struct Step {
    pub(super) what: &'static str,
    pub(super) method: Method,
    pub(super) uri: String,
    pub(super) body: Value,
    pub(super) gain: Gain,
}

/// Chooses requests. The ids come from what is there, in either workspace, and the people from everybody.
#[derive(Debug)]
pub(super) struct Steps {
    pub(super) chance: Chance,
    /// The workspace that is asked about.
    pub(super) workspace: Uuid,
    /// The secrets of links to come in with.
    pub(super) links: Vec<String>,
    /// How many titles and names there were.
    pub(super) named: u32,
}

impl Steps {
    fn name(&mut self, word: &str) -> String {
        self.named += 1;
        format!("{word}-{}.", self.named)
    }

    fn step(
        &self,
        what: &'static str,
        method: Method,
        rest: &str,
        body: Value,
        gain: Gain,
    ) -> Step {
        Step {
            what,
            method,
            uri: format!("/api/workspaces/{}{rest}", self.workspace),
            body,
            gain,
        }
    }

    /// Mostly somebody who may do it.
    fn caller<'a>(&mut self, all: &'a [Caller], may: impl Fn(&Caller) -> bool) -> &'a Caller {
        let able: Vec<_> = all.iter().filter(|caller| may(caller)).collect();
        if !self.chance.one_in(4)
            && let Some(caller) = self.chance.of(&able)
        {
            return caller;
        }
        &all[self.chance.below(all.len())]
    }

    /// Mostly one of this workspace.
    fn page<'a>(&mut self, truth: &'a Truth, fits: impl Fn(&Page) -> bool) -> Option<&'a Page> {
        let here = |page: &&Page| page.workspace == self.workspace && fits(page);
        let here: Vec<_> = truth.pages.iter().filter(here).collect();
        if self.chance.one_in(15) {
            return self.chance.of(&truth.pages);
        }
        self.chance.of(&here).copied()
    }

    fn space<'a>(&mut self, truth: &'a Truth) -> Option<&'a Space> {
        let here = |space: &&Space| space.workspace == self.workspace;
        let here: Vec<_> = truth.spaces.iter().filter(here).collect();
        if self.chance.one_in(15) {
            return self.chance.of(&truth.spaces);
        }
        self.chance.of(&here).copied()
    }

    /// Mostly one that `caller` knows of.
    fn tag<'a>(&mut self, truth: &'a Truth, caller: &Caller) -> Option<&'a Tag> {
        let known = |tag: &&Tag| !truth.hides(self.workspace, caller, tag.id);
        let known: Vec<_> = truth.tags.iter().filter(known).collect();
        if self.chance.one_in(3) || known.is_empty() {
            return self.chance.of(&truth.tags);
        }
        self.chance.of(&known).copied()
    }

    /// Tags, and the pages that they are on.
    pub(super) fn on_tags<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(12);
        if what < 6 {
            let page = self.page(truth, |page| page.trash_root.is_none())?;
            let caller = self.caller(callers, |it| truth.on_page(it, page) >= EDIT);
            let rest = format!("/pages/{}/tags/{}", page.id, self.tag(truth, caller)?.id);
            let (what, method) = match what {
                0..=3 => ("tag", Method::PUT),
                _ => ("untag", Method::DELETE),
            };
            let step = self.step(what, method, &rest, Value::Null, Gain::Nobody);
            return Some((caller, step));
        }
        let workspace = self.workspace;
        let has_role = |caller: &Caller, roles: &[&str]| {
            let role = truth.role(workspace, caller.user);
            role.is_some_and(|role| roles.contains(&role)) && caller.token().is_none()
        };
        let roles: &[&str] = match what {
            10 | 11 => &["admin", "owner"],
            _ => &["member", "admin", "owner"],
        };
        let caller = self.caller(callers, |it| has_role(it, roles));
        let color = self.chance.word(&["blue", "green", "rose"]);
        if what < 8 {
            let body = json!({ "name": self.name("TAG"), "color": color });
            let step = self.step("new tag", Method::POST, "/tags", body, Gain::Nobody);
            return Some((caller, step));
        }
        let at = format!("/tags/{}", self.tag(truth, caller)?.id);
        let step = match what {
            8 => {
                let body = json!({ "edit": "rename", "name": self.name("TAG") });
                self.step("rename a tag", Method::PATCH, &at, body, Gain::Nobody)
            }
            9 => {
                let body = json!({ "edit": "set_color", "color": color });
                self.step("colour a tag", Method::PATCH, &at, body, Gain::Nobody)
            }
            _ => {
                let (delete, nothing) = (Method::DELETE, Value::Null);
                self.step("delete a tag", delete, &at, nothing, Gain::Nobody)
            }
        };
        Some((caller, step))
    }

    /// What stands on pages. New text names a page that its author can see, or none.
    pub(super) fn on_texts<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(8);
        let page = self.page(truth, |page| page.trash_root.is_none())?;
        let caller = self.caller(callers, |it| truth.on_page(it, page) >= EDIT);
        let at = |rest: &str| format!("/pages/{}{rest}", page.id);
        if what == 0 {
            let (rest, body) = (at("/body/recover"), json!({ "from": null }));
            let step = self.step("recover", Method::POST, &rest, body, Gain::Nobody);
            return Some((caller, step));
        }
        let named = self.page(truth, |page| truth.on_page(caller, page) > 0)?;
        let link = match truth.hides(self.workspace, caller, named.id) {
            true => String::new(),
            false => format!(" See [it](zettel:page/{}).", named.id),
        };
        let text = self.name("TEXT") + &link;
        let (what, rest, body) = match what {
            // As blocks, so that the new word is stored as one: `texts.rs` looks for it.
            1 | 2 => {
                let text = json!({ "type": "text", "text": text, "marks": [] });
                let content = json!({ "type": "paragraph", "text": [text] });
                let block = json!({ "id": null, "indent": 0, "content": content });
                let all = json!({ "mode": "replace", "blocks": [block], "expected": null });
                ("write anew", "/body", all)
            }
            _ => {
                let more = json!({ "mode": "append", "markdown": text });
                ("write", "/markdown", more)
            }
        };
        let step = self.step(what, Method::PUT, &at(rest), body, Gain::Nobody);
        Some((caller, step))
    }

    /// An older version of a page is named, or put back.
    pub(super) fn on_versions<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let version = self.chance.of(&truth.versions)?;
        let page = truth.page(version.page)?;
        let caller = self.caller(callers, |it| truth.on_page(it, page) >= EDIT);
        let at = format!("/pages/{}/versions/{}", page.id, version.id);
        let step = if self.chance.one_in(2) {
            let name = json!({ "name": self.name("OLD") });
            let rest = at + "/name";
            self.step("name a version", Method::PUT, &rest, name, Gain::Nobody)
        } else {
            let (rest, nothing) = (at + "/restore", Value::Null);
            self.step(
                "restore a version",
                Method::POST,
                &rest,
                nothing,
                Gain::Nobody,
            )
        };
        Some((caller, step))
    }

    fn place(&mut self, truth: &Truth) -> Option<Value> {
        if self.chance.one_in(3) {
            let space_id = self.space(truth)?.id;
            return Some(json!({ "in": "space", "space_id": space_id }));
        }
        let page_id = self.page(truth, |page| page.trash_root.is_none())?.id;
        Some(json!({ "in": "page", "page_id": page_id }))
    }

    fn order(&mut self, truth: &Truth) -> Value {
        let to = self
            .chance
            .word(&["first", "last", "last", "last", "before", "after"]);
        match self.page(truth, |_| true) {
            Some(page) if matches!(to, "before" | "after") => {
                json!({ "to": to, "page_id": page.id })
            }
            Some(_) | None => json!({ "to": if to == "first" { "first" } else { "last" } }),
        }
    }

    fn consent(&mut self) -> (&'static str, Gain) {
        if self.chance.one_in(3) {
            ("ask", Gain::Nobody)
        } else {
            ("accept", Gain::ByFullAccess)
        }
    }

    /// Something that is about a page, or a new one.
    pub(super) fn on_pages<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(20);
        if what < 6 {
            let (parent, order) = (self.place(truth)?, self.order(truth));
            let place = id_of(&parent)?;
            let caller = self.caller(callers, |it| level_at(truth, it, place) >= EDIT);
            let title = self.name("SECRET");
            let body = json!({ "parent": parent, "order": order, "title": title, "icon": null });
            let step = self.step("create", Method::POST, "/pages", body, Gain::Nobody);
            return Some((caller, step));
        }
        let is_in_trash = matches!(what, 13..=16);
        let page = self.page(truth, |page| page.trash_root.is_some() == is_in_trash)?;
        let least = if what == 16 { FULL } else { EDIT };
        let mut caller = self.caller(callers, |it| truth.on_page(it, page) >= least);
        let at = |rest: &str| format!("/pages/{}{rest}", page.id);
        let step = match what {
            6 | 7 => {
                let body = json!({ "edit": "set_title", "title": self.name("SECRET") });
                self.step("rename", Method::PATCH, &at(""), body, Gain::Nobody)
            }
            8..=10 => {
                let (parent, order) = (self.place(truth)?, self.order(truth));
                let place = id_of(&parent)?;
                let may = |it: &Caller| {
                    truth.on_page(it, page) >= EDIT && level_at(truth, it, place) >= EDIT
                };
                caller = self.caller(callers, may);
                let (consent, gain) = self.consent();
                let body = json!({ "parent": parent, "order": order, "access_change": consent });
                self.step("move", Method::POST, &at("/move"), body, gain)
            }
            11 => {
                let body = json!({ "subpages": self.chance.word(&["all", "all", "none"]) });
                self.step(
                    "duplicate",
                    Method::POST,
                    &at("/duplicate"),
                    body,
                    Gain::Nobody,
                )
            }
            13 => self.step(
                "restore",
                Method::POST,
                &at("/restore"),
                json!({ "to": "original" }),
                Gain::Nobody,
            ),
            14 | 15 => {
                let (consent, gain) = self.consent();
                let body =
                    json!({ "to": "into", "parent": self.place(truth)?, "access_change": consent });
                self.step(
                    "restore elsewhere",
                    Method::POST,
                    &at("/restore"),
                    body,
                    gain,
                )
            }
            16 => self.step("delete", Method::DELETE, &at(""), Value::Null, Gain::Nobody),
            17 => {
                let body = json!({ "order": { "to": "last" } });
                self.step(
                    "favourite",
                    Method::PUT,
                    &at("/favorite"),
                    body,
                    Gain::Nobody,
                )
            }
            18 => self.step(
                "visit",
                Method::PUT,
                &at("/visit"),
                Value::Null,
                Gain::Nobody,
            ),
            _ => self.step(
                "trash",
                Method::POST,
                &at("/trash"),
                Value::Null,
                Gain::Nobody,
            ),
        };
        Some((caller, step))
    }

    fn grant(&mut self, truth: &Truth, callers: &[Caller]) -> Option<Value> {
        let groups: Vec<_> = truth
            .groups
            .iter()
            .filter(|it| it.0 == self.workspace)
            .collect();
        let grantee = match (self.chance.below(5), self.chance.of(&groups)) {
            (0, _) => json!({ "kind": "everyone" }),
            (1, Some(group)) => json!({ "kind": "group", "group_id": group.1 }),
            _ => json!({ "kind": "user", "user_id": self.chance.of(callers)?.user }),
        };
        let change = if self.chance.one_in(3) {
            json!({ "change": "remove" })
        } else {
            let level = self.chance.word(&["view", "comment", "edit", "full"]);
            json!({ "change": "set", "level": level })
        };
        Some(json!({ "grantee": grantee, "change": change }))
    }

    /// Who a page or a space is shared with.
    pub(super) fn on_access<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let what = self.chance.below(14);
        if what >= 11 {
            let space = self.space(truth)?;
            let caller = self.caller(callers, |it| truth.on_space(it, space) == FULL);
            let rest = format!("/spaces/{}/access", space.id);
            let grant = self.grant(truth, callers)?;
            let step = self.step(
                "share a space",
                Method::PUT,
                &rest,
                grant,
                Gain::ByFullAccess,
            );
            return Some((caller, step));
        }
        let page = self.page(truth, |page| page.trash_root.is_none())?;
        let caller = self.caller(callers, |it| truth.on_page(it, page) == FULL);
        let at = |rest: &str| format!("/pages/{}{rest}", page.id);
        let step = match what {
            0..=3 => {
                let grant = self.grant(truth, callers)?;
                self.step(
                    "share",
                    Method::PUT,
                    &at("/access"),
                    grant,
                    Gain::ByFullAccess,
                )
            }
            4 | 5 => {
                let body = json!({ "keep": self.chance.word(&["only_me", "current_people"]) });
                self.step(
                    "restrict",
                    Method::POST,
                    &at("/access/restrict"),
                    body,
                    Gain::ByFullAccess,
                )
            }
            // By a person: no program gets in there.
            9 | 10 => {
                let caller = self.caller(callers, |it| {
                    it.token().is_none() && truth.on_page(it, page) == FULL
                });
                let shows = self
                    .chance
                    .word(&["page_and_below", "page_and_below", "page"]);
                let body = json!({ "shows": shows, "ends_at": null });
                let rest = at("/public-link");
                // Whoever changes it keeps it from then on.
                let has_one = truth.public_links.iter().any(|link| link.page == page.id);
                let (what, method) = match has_one {
                    true => ("change a link", Method::PUT),
                    false => ("publish", Method::POST),
                };
                let step = self.step(what, method, &rest, body, Gain::Nobody);
                return Some((caller, step));
            }
            6 => self.step(
                "inherit",
                Method::POST,
                &at("/access/inherit"),
                Value::Null,
                Gain::ByFullAccess,
            ),
            _ => {
                let level = self.chance.word(&["view", "comment", "edit"]);
                let body = json!({ "level": level, "label": "", "lifetime": "week" });
                self.step(
                    "invite a guest",
                    Method::POST,
                    &at("/guest-invites"),
                    body,
                    Gain::Nobody,
                )
            }
        };
        Some((caller, step))
    }

    /// Who is in the workspace and as what, and what an admin does.
    pub(super) fn on_people<'a>(
        &mut self,
        truth: &Truth,
        callers: &'a [Caller],
    ) -> Option<(&'a Caller, Step)> {
        let workspace = self.workspace;
        let is_admin = |caller: &Caller| {
            matches!(truth.role(workspace, caller.user), Some("admin" | "owner"))
                && caller.token().is_none()
        };
        let what = self.chance.below(11);
        if what < 3 {
            // Anybody at a browser, whoever the link was for.
            let caller = self.caller(callers, |it| {
                truth.role(workspace, it.user).is_none() && it.token().is_none()
            });
            let body = json!({ "token": self.links.pop()?, "account": { "kind": "current" } });
            let step = Step {
                what: "come in",
                method: Method::POST,
                uri: "/api/auth/invites/accept".to_owned(),
                body,
                gain: Gain::Only(caller.user),
            };
            return Some((caller, step));
        }
        let caller = self.caller(callers, is_admin);
        let user = self.chance.of(callers)?.user;
        let groups: Vec<_> = truth.groups.iter().filter(|it| it.0 == workspace).collect();
        let group = self.chance.of(&groups)?.1;
        let step = match what {
            3 => {
                let role = self.chance.word(&["guest", "member", "member"]);
                let body = json!({ "role": role, "label": "", "lifetime": "week" });
                self.step("invite", Method::POST, "/invites", body, Gain::Nobody)
            }
            4 | 5 => {
                let role = self.chance.word(&["guest", "member", "member", "admin"]);
                let rest = format!("/members/{user}");
                self.step(
                    "role",
                    Method::PATCH,
                    &rest,
                    json!({ "role": role }),
                    Gain::Only(user),
                )
            }
            6 => self.step(
                "remove",
                Method::DELETE,
                &format!("/members/{user}"),
                Value::Null,
                Gain::Nobody,
            ),
            7 => {
                let rest = format!("/groups/{group}/members/{user}");
                self.step(
                    "into a group",
                    Method::PUT,
                    &rest,
                    Value::Null,
                    Gain::Only(user),
                )
            }
            8 => {
                let rest = format!("/groups/{group}/members/{user}");
                self.step(
                    "out of a group",
                    Method::DELETE,
                    &rest,
                    Value::Null,
                    Gain::Nobody,
                )
            }
            9 => {
                let everyone = self.chance.word(&["", "view", "edit", "full"]);
                let everyone = if everyone.is_empty() {
                    Value::Null
                } else {
                    json!(everyone)
                };
                let body = json!({ "name": self.name("ROOM"), "icon": null, "everyone": everyone });
                self.step("new space", Method::POST, "/spaces", body, Gain::Nobody)
            }
            _ => {
                let lists: Vec<_> = truth
                    .lists
                    .iter()
                    .filter(|list| list.workspace == workspace && truth.is_orphaned(list))
                    .collect();
                let list = self.chance.of(&lists)?.id;
                let rest = format!("/orphans/{list}/takeover");
                let body = json!({ "reason": "they left" });
                self.step(
                    "take over",
                    Method::POST,
                    &rest,
                    body,
                    Gain::Only(caller.user),
                )
            }
        };
        Some((caller, step))
    }
}

/// The page or the space that a page is put in.
fn id_of(parent: &Value) -> Option<Uuid> {
    let id = parent.get("page_id").or_else(|| parent.get("space_id"))?;
    id.as_str()?.parse().ok()
}

/// What somebody may do with a page or a space.
fn level_at(truth: &Truth, caller: &Caller, id: Uuid) -> i16 {
    let page = truth.page(id).map(|page| truth.on_page(caller, page));
    let space = truth.spaces.iter().find(|space| space.id == id);
    let space = space.map(|space| truth.on_space(caller, space));
    page.or(space).unwrap_or(0)
}
