//! Who may open what, worked out a second time: from the rows alone, going from page to page up to the
//! space. It never looks at the list that a page has stored, which is what the server goes by.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use serde::Deserialize;
use uuid::Uuid;
use zettel_api::AuditAction;
use zettel_test_support::TestDb;

use super::known::{Known, ids_in, marks};
use super::people::Caller;
use super::visitors::PublicLink;
use super::{databases, properties, texts};

pub(super) const VIEW: i16 = 10;
pub(super) const EDIT: i16 = 30;
pub(super) const FULL: i16 = 40;

const STATE: &str = "SELECT json_build_object(
  'members', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'user', user_id,
      'role', role) ORDER BY workspace_id, user_id), '[]') FROM memberships),
  'grouped', (SELECT coalesce(json_agg(json_build_array(group_id, user_id)
      ORDER BY group_id, user_id), '[]') FROM group_members),
  'groups', (SELECT coalesce(json_agg(json_build_array(workspace_id, id) ORDER BY id), '[]') FROM groups),
  'spaces', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id, 'name', name,
      'owner', owner_id) ORDER BY id), '[]') FROM spaces),
  'lists', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'space', space_id, 'page', page_id, 'stands_alone', inherits_from IS NULL) ORDER BY id), '[]')
      FROM access_lists),
  'grants', (SELECT coalesce(json_agg(json_build_object('list', access_list_id, 'user', user_id,
      'group', group_id, 'level', level) ORDER BY access_list_id, user_id, group_id), '[]')
      FROM access_grants),
  'pages', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'space', space_id, 'parent', parent_id, 'title', title, 'other_names', other_names,
      'trash_root', trash_root_id)
      ORDER BY id), '[]') FROM pages),
  'edited_with', (SELECT coalesce(json_object_agg(id, edited_token), '{}') FROM pages WHERE edited_token IS NOT NULL),
  'files', (SELECT coalesce(json_agg(json_build_object('id', id, 'page', page_id, 'name', name)
      ORDER BY id), '[]') FROM files),
  'versions', (SELECT coalesce(json_agg(json_build_object('id', id, 'page', page_id) ORDER BY id), '[]')
      FROM page_revision),
  'tags', (SELECT coalesce(json_agg(json_build_object('workspace', o.workspace_id, 'id', o.id, 'name', o.name,
      'pages', (SELECT coalesce(json_agg(page_id ORDER BY page_id), '[]') FROM property_values v
                 WHERE v.workspace_id = o.workspace_id AND v.option_id = o.id)) ORDER BY o.id), '[]')
      FROM property_options o JOIN properties t
        ON t.workspace_id = o.workspace_id AND t.id = o.property_id AND t.role = 'tags'),
  'imports', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id, 'by', created_by,
      'file', file_name, 'root', root_page_id, 'notes', (SELECT coalesce(json_agg(json_build_object(
        'page', page_id, 'title', title) ORDER BY ordinal), '[]') FROM import_items n
                 WHERE n.workspace_id = i.workspace_id AND n.import_id = i.id)) ORDER BY id), '[]')
      FROM imports i),
  'invites', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'page', page_id, 'level', level) ORDER BY id), '[]') FROM invites),
  'public_links', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'page', page_id, 'shows', shows, 'kept_by', kept_by, 'hash', encode(secret_sha256, 'hex'))
      ORDER BY id), '[]') FROM public_links),
  'tokens', (SELECT coalesce(json_agg(json_build_object('id', id, 'user', user_id, 'space', space_id)
      ORDER BY id), '[]') FROM api_tokens),
  'sessions', (SELECT coalesce(json_agg(json_build_array(id, user_id) ORDER BY id), '[]') FROM sessions),
  'log', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'actor', actor_id, 'action', action, 'subject', subject_id, 'detail', detail) ORDER BY id), '[]')
    FROM audit_log),
  'programs_did', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id,
      'user', user_id, 'token', token_id, 'subject', subject_id,
      'was', concat_ws(' ', was_title, became_title, array_to_string(was_other_names || became_other_names, ' '))) ORDER BY id), '[]') FROM token_activity),
  'server_log', (SELECT coalesce(json_agg(id ORDER BY id), '[]') FROM instance_audit_log),
  'workspaces', (SELECT coalesce(json_agg(id ORDER BY id), '[]') FROM workspaces WHERE deleted_at IS NULL),
  'connections', (SELECT coalesce(json_agg(json_build_array(workspace_id, connection_id)
      ORDER BY connection_id, workspace_id), '[]') FROM (TABLE ai_connection_workspaces UNION ALL
      SELECT w.id, c.id FROM workspaces w, ai_connections c
       WHERE c.reach = 'made_by_admins' AND w.made_by_admin) offered (workspace_id, connection_id)),
  'open_spaces', (SELECT coalesce(json_agg(id ORDER BY id), '[]') FROM spaces
       WHERE assistant = 'open' AND (kind = 'team' OR owner_id IS NOT NULL)),
  'asked_by', (SELECT coalesce(json_agg(json_build_array(a.workspace_id, a.user_id)
      ORDER BY a.workspace_id, a.user_id), '[]')
      FROM ai_agreements a JOIN ai_workspaces w ON w.workspace_id = a.workspace_id
      JOIN ai_connections c ON c.id = w.connection_id AND c.origin = a.origin
      JOIN workspaces made ON made.id = a.workspace_id
     WHERE CASE WHEN c.reach = 'chosen' THEN (a.workspace_id, c.id) IN (TABLE ai_connection_workspaces)
                ELSE made.made_by_admin END),
  'talks', (SELECT coalesce(json_agg(json_build_object('workspace', c.workspace_id, 'id', c.id, 'user', c.user_id,
      'turns', (SELECT coalesce(json_agg(t.id ORDER BY t.id), '[]') FROM ai_turns t
                 WHERE t.workspace_id = c.workspace_id AND t.conversation_id = c.id)) ORDER BY c.id), '[]')
      FROM ai_conversations c),
  'accounts', (SELECT coalesce(json_agg(id ORDER BY id), '[]') FROM users))::text";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Member {
    workspace: Uuid,
    user: Uuid,
    role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Space {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) owner: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct List {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    space: Uuid,
    pub(super) page: Option<Uuid>,
    /// Nothing above it counts. True for the list of a space as well.
    pub(super) stands_alone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Grant {
    list: Uuid,
    user: Option<Uuid>,
    group: Option<Uuid>,
    level: i16,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Page {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) space: Uuid,
    pub(super) parent: Option<Uuid>,
    pub(super) title: String,
    other_names: Vec<String>,
    /// The page it went to the trash with.
    pub(super) trash_root: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct File {
    pub(super) id: Uuid,
    pub(super) page: Uuid,
    name: String,
}

impl File {
    pub(super) fn marks(&self) -> BTreeSet<String> {
        marks(&self.name)
    }
}

/// An older version of a page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Version {
    pub(super) id: Uuid,
    pub(super) page: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Tag {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) name: String,
    /// Those that have it.
    pub(super) pages: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Import {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) by: Option<Uuid>,
    file: String,
    root: Option<Uuid>,
    notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Note {
    /// What it became, or will become.
    page: Option<Uuid>,
    title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Invite {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) page: Option<Uuid>,
    pub(super) level: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Token {
    pub(super) id: Uuid,
    user: Uuid,
    /// The only one it may go into.
    space: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct LogLine {
    workspace: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
    action: AuditAction,
    subject: Option<Uuid>,
    detail: Option<String>,
}

/// The link that a line names by its id: one whose address was shown again, or made anew, or that has another keeper. A
/// page has several, so the line says which. The link may have ended since. An admin had its id from the list
/// of links while it was there, and the id opens nothing.
fn link_named(line: &LogLine) -> BTreeSet<Uuid> {
    let about_one = [
        AuditAction::PublicLinkAddressShown,
        AuditAction::PublicLinkRenewed,
        AuditAction::PublicLinkTaken,
    ];
    let detail = line.detail.as_deref();
    let detail = detail.filter(|_| about_one.contains(&line.action));
    detail.map(ids_in).unwrap_or_default()
}

/// What a program asked for, also if it was refused.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Asked {
    workspace: Uuid,
    id: Uuid,
    user: Uuid,
    token: Uuid,
    subject: Option<Uuid>,
    /// What the page was called before, if it was renamed.
    was: String,
}

/// What somebody has asked the assistant of the server.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Talk {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) user: Uuid,
    /// The questions in it.
    pub(super) turns: Vec<Uuid>,
}

/// What is stored, at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Truth {
    members: Vec<Member>,
    grouped: Vec<(Uuid, Uuid)>,
    pub(super) groups: Vec<(Uuid, Uuid)>,
    pub(super) spaces: Vec<Space>,
    pub(super) lists: Vec<List>,
    grants: Vec<Grant>,
    pub(super) pages: Vec<Page>,
    /// What the token is called that has edited a page.
    edited_with: BTreeMap<Uuid, String>,
    pub(super) files: Vec<File>,
    pub(super) versions: Vec<Version>,
    pub(super) tags: Vec<Tag>,
    pub(super) imports: Vec<Import>,
    pub(super) invites: Vec<Invite>,
    pub(super) public_links: Vec<PublicLink>,
    pub(super) tokens: Vec<Token>,
    sessions: Vec<(Uuid, Uuid)>,
    log: Vec<LogLine>,
    programs_did: Vec<Asked>,
    server_log: Vec<Uuid>,
    pub(super) accounts: Vec<Uuid>,
    /// Those that are not deleted.
    workspaces: Vec<Uuid>,
    /// To providers of language models, each with the workspace that may choose it.
    connections: Vec<(Uuid, Uuid)>,
    /// The spaces that the assistant of the server may read.
    pub(super) open_spaces: Vec<Uuid>,
    /// Each workspace with a person for whom the assistant works there: it is on, and they have agreed.
    pub(super) asked_by: Vec<(Uuid, Uuid)>,
    pub(super) talks: Vec<Talk>,
    /// Everybody who was ever in a workspace. What they made still names them.
    #[serde(skip)]
    ever: BTreeSet<(Uuid, Uuid)>,
    /// What stands on each page, or has stood there.
    #[serde(skip)]
    texts: BTreeMap<Uuid, Known>,
    /// What only its older versions have, for whoever may edit it.
    #[serde(skip)]
    older: BTreeMap<Uuid, Known>,
    #[serde(skip)]
    pub(super) properties: properties::Stored,
    #[serde(skip)]
    pub(super) databases: databases::Stored,
}

impl Truth {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
        let rows = db.texts(STATE, &[]).await?;
        let row = rows.into_iter().flatten().next().context("no rows")?;
        let mut truth: Self = serde_json::from_str(&row)?;
        let members = truth.members.iter();
        truth.ever = members.map(|it| (it.workspace, it.user)).collect();
        truth.texts = texts::read(db, texts::NOW).await?;
        truth.older = texts::read(db, texts::BEFORE).await?;
        truth.properties = properties::Stored::read(db).await?;
        truth.databases = databases::Stored::read(db).await?;
        Ok(truth)
    }

    /// What there is of one workspace to ask about.
    pub(super) fn things_of(&self, workspace: Uuid) -> Self {
        let mut some = self.clone();
        some.pages.retain(|it| it.workspace == workspace);
        some.spaces.retain(|it| it.workspace == workspace);
        some.tags.retain(|it| it.workspace == workspace);
        some.imports.retain(|it| it.workspace == workspace);
        some.talks.retain(|it| it.workspace == workspace);
        let pages: BTreeSet<Uuid> = some.pages.iter().map(|it| it.id).collect();
        some.files.retain(|it| pages.contains(&it.page));
        some.versions.retain(|it| pages.contains(&it.page));
        some.databases.keep(|page| pages.contains(&page));
        some
    }

    /// What is stored now, after `self`.
    pub(super) async fn next(&self, db: &TestDb) -> Result<Self> {
        let mut truth = Self::read(db).await?;
        truth.ever.extend(&self.ever);
        Ok(truth)
    }

    /// Whether nothing else is stored than in `other`, but for the note that a program asked for something, and what
    /// the server does by itself some time after a text was changed: it keeps a version, and what was replaced goes from
    /// the document.
    pub(super) fn is_unchanged_in(&self, other: &Self) -> bool {
        let programs_did = self.programs_did.clone();
        let mut texts = other.texts.iter();
        let has_no_new_text = texts.all(|(page, now)| {
            let then = self.texts.get(page);
            then.is_some_and(|then| now.is_within(then))
        });
        has_no_new_text
            && *self
                == Self {
                    programs_did,
                    versions: self.versions.clone(),
                    older: self.older.clone(),
                    edited_with: self.edited_with.clone(),
                    texts: self.texts.clone(),
                    ..other.clone()
                }
    }

    pub(super) fn role(&self, workspace: Uuid, user: Uuid) -> Option<&str> {
        let mut members = self.members.iter();
        let member = members.find(|it| it.workspace == workspace && it.user == user)?;
        Some(member.role.as_str())
    }

    pub(super) fn page(&self, id: Uuid) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }

    fn list_of_space(&self, space: Uuid) -> Option<&List> {
        let mut lists = self.lists.iter();
        lists.find(|list| list.page.is_none() && list.space == space)
    }

    /// The lists that count for a page, the nearest first.
    pub(super) fn lists_of(&self, page: &Page) -> Vec<&List> {
        let mut found = Vec::new();
        let mut at = Some(page);
        while let Some(page) = at {
            let own = self.lists.iter().find(|list| list.page == Some(page.id));
            found.extend(own);
            if own.is_some_and(|list| list.stands_alone) {
                return found;
            }
            if page.parent.is_none() {
                found.extend(self.list_of_space(page.space));
            }
            at = page.parent.and_then(|parent| self.page(parent));
        }
        found
    }

    /// The most that `lists` give somebody in a browser. Zero is nothing.
    fn most(&self, workspace: Uuid, user: Uuid, lists: &[&List]) -> i16 {
        let Some(role) = self.role(workspace, user) else {
            return 0;
        };
        let is_guest = role == "guest";
        let counts = |grant: &&Grant| match (grant.user, grant.group) {
            (Some(one), _) => one == user,
            (None, Some(group)) => self.grouped.contains(&(group, user)),
            (None, None) => !is_guest,
        };
        let on_them = |grant: &&Grant| lists.iter().any(|list| list.id == grant.list);
        let grants = self.grants.iter().filter(on_them).filter(counts);
        let most = grants.map(|grant| grant.level).max().unwrap_or(0);
        if is_guest { most.min(EDIT) } else { most }
    }

    /// What somebody in a browser may do with a page.
    pub(super) fn person_on_page(&self, user: Uuid, page: &Page) -> i16 {
        self.most(page.workspace, user, &self.lists_of(page))
    }

    pub(super) fn person_on_space(&self, user: Uuid, space: &Space) -> i16 {
        let list = self.list_of_space(space.id);
        list.map_or(0, |list| self.most(space.workspace, user, &[list]))
    }

    /// Whether nobody has full access to what this list is about any more.
    pub(super) fn is_orphaned(&self, list: &List) -> bool {
        let page = list.page.and_then(|page| self.page(page));
        let members = self.members.iter();
        let mut members = members.filter(|member| member.workspace == list.workspace);
        list.stands_alone
            && !members.any(|member| {
                let level = match page {
                    Some(page) => self.person_on_page(member.user, page),
                    None => self.most(list.workspace, member.user, &[list]),
                };
                level == FULL
            })
    }

    /// Everything in every workspace that an answer to `caller` may name.
    pub(super) fn known(&self, caller: &Caller) -> Known {
        let mut known = Known::default();
        if !self.is_signed_in(caller) {
            return known;
        }
        known.ids.insert(caller.user);
        let sessions = self.sessions.iter().filter(|it| it.1 == caller.user);
        known.ids.extend(sessions.map(|it| it.0));
        // With the space that they chose for a token, whatever they may do there now.
        for token in self.tokens.iter().filter(|it| it.user == caller.user) {
            known.ids.insert(token.id);
            known.ids.extend(token.space);
        }
        if caller.runs_the_server {
            known.ids.extend(&self.accounts);
            known.ids.extend(&self.server_log);
            // They say which of them may use a connection.
            known.ids.extend(&self.workspaces);
            known.ids.extend(self.connections.iter().map(|it| it.1));
        }
        let workspaces: BTreeSet<_> = self.members.iter().map(|it| it.workspace).collect();
        // That they are there, and nothing that is in them. They are also told for whom the server fetches previews.
        if caller.runs_the_server {
            known.ids.extend(&workspaces);
        }
        for workspace in workspaces {
            let is_open = caller.only_with.is_none_or(|only| only == workspace);
            if let Some(role) = self.role(workspace, caller.user).filter(|_| is_open) {
                known = known.and(self.known_in(workspace, caller, role));
            }
        }
        known
    }

    fn known_in(&self, workspace: Uuid, caller: &Caller, role: &str) -> Known {
        let mut known = Known::default();
        known.ids.insert(workspace);
        let ever = self.ever.iter().filter(|it| it.0 == workspace);
        known.ids.extend(ever.map(|it| it.1));
        for page in self.pages.iter().filter(|it| it.workspace == workspace) {
            let level = self.on_page(caller, page);
            if level > 0 {
                known.ids.insert(page.id);
                known.marks.extend(marks(&page.title));
                known.marks.extend(marks(&page.other_names.concat()));
                // The ids in it as well: whoever wrote a link to another page has told its readers of it.
                known = known.and(self.texts.get(&page.id).cloned().unwrap_or_default());
                for file in self.files.iter().filter(|file| file.page == page.id) {
                    known.ids.insert(file.id);
                    known.marks.extend(marks(&file.name));
                }
            }
            if level >= EDIT {
                let token = self.edited_with.get(&page.id);
                known
                    .marks
                    .extend(token.map(|it| marks(it)).unwrap_or_default());
            }
            if level >= EDIT && page.trash_root.is_none() {
                let versions = self.versions.iter().filter(|it| it.page == page.id);
                known.ids.extend(versions.map(|version| version.id));
                known = known.and(self.older.get(&page.id).cloned().unwrap_or_default());
            }
            if level == FULL {
                let mut invites: Vec<_> = self.invites.iter().collect();
                invites.retain(|invite| invite.page == Some(page.id));
                known.ids.extend(invites.iter().map(|invite| invite.id));
                let links = self.public_links.iter();
                let links = links.filter(|link| link.page == page.id);
                known.ids.extend(links.map(|link| link.id));
            }
        }
        for space in self.spaces.iter().filter(|it| it.workspace == workspace) {
            if self.on_space(caller, space) > 0 {
                known.ids.insert(space.id);
                known.marks.extend(marks(&space.name));
            }
        }
        for tag in self.tags.iter().filter(|it| it.workspace == workspace) {
            if self.knows_tag(caller, tag) {
                known.ids.insert(tag.id);
                known.marks.extend(marks(&tag.name));
            }
        }
        for import in self.imports.iter().filter(|it| it.workspace == workspace) {
            if self.knows_import(caller, import) {
                self.known_of_import(caller, import, &mut known);
            }
        }
        known = known
            .and(self.properties.known_in(self, workspace, caller))
            .and(self.databases.known_in(self, workspace, caller));
        // Of the pages that an answer rests on they are told what they can open now, as above.
        for talk in self.talks.iter().filter(|it| self.has_talk(caller, it)) {
            known.ids.insert(talk.id);
            known.ids.extend(&talk.turns);
        }
        // What their own programs named, whatever they may do with it now. But where a page was before
        // is only for those who can see that place, and what it was called for those who can open it.
        let own = self.programs_did.iter();
        for asked in own.filter(|it| it.workspace == workspace && it.user == caller.user) {
            known.ids.extend([asked.id, asked.token]);
            known.ids.extend(asked.subject);
            let page = asked.subject.and_then(|page| self.page(page));
            if page.is_some_and(|page| self.on_page(caller, page) > 0) {
                known.marks.extend(marks(&asked.was));
            }
        }
        if role != "guest" {
            let groups = self.groups.iter().filter(|it| it.0 == workspace);
            known.ids.extend(groups.map(|it| it.1));
        }
        if matches!(role, "admin" | "owner") {
            self.known_to_admins(workspace, caller, &mut known);
        }
        known
    }

    /// Whoever made an import has read the notes themselves. An admin sees that somebody else has imported
    /// something, and which pages it became, but not what they are called.
    fn known_of_import(&self, caller: &Caller, import: &Import, known: &mut Known) {
        known.ids.insert(import.id);
        known.ids.extend(import.root);
        known.marks.extend(marks(&import.file));
        known
            .ids
            .extend(import.notes.iter().filter_map(|it| it.page));
        if import.by == Some(caller.user) {
            let titles = import.notes.iter().map(|note| marks(&note.title));
            known.marks.extend(titles.flatten());
        }
    }

    /// The log, invites to the workspace, and lists that nobody has. An admin reads the name of a space they
    /// cannot open only where the log has a line about what they did with it themselves.
    fn known_to_admins(&self, workspace: Uuid, caller: &Caller, known: &mut Known) {
        for line in self.log.iter().filter(|it| it.workspace == workspace) {
            known.ids.insert(line.id);
            let detail = line.detail.as_deref().unwrap_or_default();
            let reads_it = |page: Uuid| {
                let page = self.page(page);
                page.is_some_and(|page| self.on_page(caller, page) > 0)
            };
            // They knew of every tag, and of every property of the workspace. That of a database is for whoever can
            // open it.
            let was_known = line.action == AuditAction::TagDeleted
                || (matches!(
                    line.action,
                    AuditAction::PropertyDeleted | AuditAction::OptionDeleted
                ) && (line.subject).is_some_and(|id| id == workspace || reads_it(id)));
            if line.actor == Some(caller.user) || was_known {
                known.marks.extend(marks(detail));
            }
            // They meant a link that they have taken back, and not one that ended because of something else.
            let is_consequence =
                line.action == AuditAction::PublicLinkEnded && detail != "withdrawn";
            let is_own = line.actor == Some(caller.user) && !is_consequence;
            // Neither a page nor a space, so somebody who was there, or a thing without a title.
            let is_plain = marks(detail).is_empty()
                && (line.subject).is_some_and(|id| !self.hides(workspace, caller, id));
            if is_plain || is_own || was_known {
                known.ids.extend(line.subject);
            }
            known.ids.extend(link_named(line));
        }
        let offered = self.connections.iter().filter(|it| it.0 == workspace);
        known.ids.extend(offered.map(|it| it.1));
        let invites = self.invites.iter();
        let invites = invites.filter(|it| it.workspace == workspace && it.page.is_none());
        known.ids.extend(invites.map(|invite| invite.id));
        // Of every page, also one that they cannot open and that is not named.
        let links = self.public_links.iter();
        let links = links.filter(|link| link.workspace == workspace);
        known.ids.extend(links.map(|link| link.id));
        // Where it is, so that they can go there once they have taken it over, but not what it is called.
        for list in self.lists.iter().filter(|it| it.workspace == workspace) {
            if self.is_orphaned(list) {
                known.ids.insert(list.id);
                known.ids.insert(list.page.unwrap_or(list.space));
            }
        }
    }
}
