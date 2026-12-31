//! What somebody may do who asks: at a browser, with a program, or as the assistant of the server for a person.
//! It is worked out from the rows that [`Truth`] has read, and never by the lists that the server goes by.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use uuid::Uuid;
use zettel_server::Config;

use super::known::ids_in;
use super::people::Caller;
use super::truth::{Import, Page, Space, Tag, Talk, Truth, VIEW};

/// What every person is called here, with a number and a `.` after it.
const PERSON: &str = "PERSON-";

impl Truth {
    /// Fails if a text tells of a person: by a name, which is a mark here, or by the id of an account, its own
    /// person's included. Nor does it say where this server is. That is all the assistant may be answered:
    /// what it reads goes to a provider of language models, and nobody was asked about that but its person.
    pub(super) fn names_nobody(&self, text: &str) -> Result<()> {
        ensure!(
            !text.contains(PERSON),
            "it has the name of a person: {text}"
        );
        let accounts: BTreeSet<Uuid> = self.accounts.iter().copied().collect();
        let accounts: Vec<_> = ids_in(text).intersection(&accounts).copied().collect();
        ensure!(
            accounts.is_empty(),
            "it has the accounts {accounts:?}: {text}"
        );
        // Not any address: a person can have written one into a property.
        let own = Config::for_tests().public_url.link("");
        ensure!(
            !text.contains(own.as_str()),
            "it has an address of the server: {text}"
        );
        Ok(())
    }

    /// Whether a program can still sign in. Everybody at a browser can.
    pub(super) fn is_signed_in(&self, caller: &Caller) -> bool {
        let is_there = |id| self.tokens.iter().any(|token| token.id == id);
        caller.token().is_none_or(is_there)
    }

    /// Whether `caller` reads in this space at all, if it is the assistant of the server: the workspace has
    /// the assistant, its person has agreed to where their text goes now, and the space is open to it.
    /// Everybody else does.
    fn is_let_into(&self, caller: &Caller, workspace: Uuid, space: Uuid) -> bool {
        !caller.is_assistant
            || (self.asked_by.contains(&(workspace, caller.user))
                && self.open_spaces.contains(&space))
    }

    /// Whether the assistant of the server works for its person in `workspace`. Everybody else is who they
    /// are.
    pub(super) fn is_asked_for(&self, workspace: Uuid, caller: &Caller) -> bool {
        !caller.is_assistant || self.asked_by.contains(&(workspace, caller.user))
    }

    /// What `caller` may do with a page: no more than a token's scope, and with one for a single space
    /// only what is shared through that space. What is shared beyond it can be read at most, and what stands
    /// alone not at all. The assistant reads what its person reads, in a space that is open to it.
    pub(super) fn on_page(&self, caller: &Caller, page: &Page) -> i16 {
        if !self.is_signed_in(caller) || !self.is_let_into(caller, page.workspace, page.space) {
            return 0;
        }
        let level = self.person_on_page(caller.user, page).min(caller.ceiling);
        let Some(space) = caller.only_in else {
            return level;
        };
        let lists = self.lists_of(page);
        let through_the_space = lists.last().is_some_and(|list| list.page.is_none());
        match (page.space == space && through_the_space, lists.len()) {
            (false, _) => 0,
            (true, 1) => level,
            (true, _) => level.min(VIEW),
        }
    }

    pub(super) fn on_space(&self, caller: &Caller, space: &Space) -> i16 {
        let is_elsewhere = caller.only_in.is_some_and(|only| only != space.id)
            || !self.is_let_into(caller, space.workspace, space.id);
        if is_elsewhere || !self.is_signed_in(caller) {
            return 0;
        }
        self.person_on_space(caller.user, space).min(caller.ceiling)
    }

    /// Whether somebody who is no guest asks, with nothing that keeps them in some spaces.
    pub(super) fn is_full_member(&self, workspace: Uuid, caller: &Caller) -> bool {
        let is_open = caller.only_with.is_none_or(|only| only == workspace);
        let role = self.role(workspace, caller.user).filter(|_| is_open);
        role.is_some_and(|role| role != "guest") && caller.only_in.is_none() && !caller.is_assistant
    }

    /// Everybody but guests knows all tags. A guest, and a program for one space, know of a tag by a page that
    /// they can read.
    pub(super) fn knows_tag(&self, caller: &Caller, tag: &Tag) -> bool {
        let mut pages = tag.pages.iter().filter_map(|page| self.page(*page));
        self.is_signed_in(caller)
            && (self.is_full_member(tag.workspace, caller)
                || pages.any(|page| self.on_page(caller, page) > 0))
    }

    /// An import is for whoever made it, and for admins, at a browser.
    pub(super) fn knows_import(&self, caller: &Caller, import: &Import) -> bool {
        let is_admin = matches!(
            self.role(import.workspace, caller.user),
            Some("admin" | "owner")
        );
        caller.token().is_none()
            && self.is_full_member(import.workspace, caller)
            && (is_admin || import.by == Some(caller.user))
    }

    /// What somebody asked the assistant is for them, at a browser, while they are more than a guest: not for
    /// a program of theirs, not for the assistant, and for nobody else whatever their role.
    pub(super) fn has_talk(&self, caller: &Caller, talk: &Talk) -> bool {
        talk.user == caller.user
            && caller.token().is_none()
            && self.is_full_member(talk.workspace, caller)
    }

    /// Whether this is a page, a space, a tag, an import or a conversation that `caller` may not know of when they ask in
    /// `workspace`: it is not theirs to open, or in another one.
    pub(super) fn hides(&self, workspace: Uuid, caller: &Caller, id: Uuid) -> bool {
        if let Some(page) = self.page(id) {
            return page.workspace != workspace || self.on_page(caller, page) == 0;
        }
        if let Some(tag) = self.tags.iter().find(|tag| tag.id == id) {
            return tag.workspace != workspace || !self.knows_tag(caller, tag);
        }
        if let Some(import) = self.imports.iter().find(|import| import.id == id) {
            return import.workspace != workspace || !self.knows_import(caller, import);
        }
        if let Some(talk) = self.talks.iter().find(|talk| talk.id == id) {
            return talk.workspace != workspace || !self.has_talk(caller, talk);
        }
        if self.properties.hides(self, workspace, caller, id) {
            return true;
        }
        let mut spaces = self.spaces.iter();
        let space = spaces.find(|space| space.id == id);
        space.is_some_and(|it| it.workspace != workspace || self.on_space(caller, it) == 0)
    }
}
