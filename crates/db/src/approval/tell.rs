//! What functions that write call, so that a transaction knows what it does. Whatever compares two moments
//! takes what it saw at the first one ([`Before`]); without an [`Approver`](super::Approver) nobody looks,
//! and all of this does nothing.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, Grantee, GroupId, PageId, SharingMode, SpaceId, SpaceName, TagEdit,
    TagId, TagName, UserId, WorkspaceRole,
};

use super::deed::{
    Change, Deed, Hidden, InGroup, Label, Named, Opens, People, Place, Readers, Returned, Thing,
    Who,
};
use super::measure::{
    Along, Lists, below, label_of_group, label_of_tag, lists_of, lists_of_pages, lists_with,
    members, opens, pages_with, people_on, people_on_any, place_of, seen_lists, space_label,
    spot_of, who, who_sees,
};
use crate::DbError;
use crate::access::{level_on, private_list, stored_list};
use crate::write::WorkspaceTx;

/// A page or a space as it was before a change.
#[derive(Debug)]
pub(crate) struct Before {
    thing: Thing,
    people: People,
    /// The lists of what goes along with it.
    lists: Vec<Uuid>,
}

/// Somebody that a page or a space is about to be shared with, or not any more.
#[derive(Debug)]
pub(crate) struct BeforeShare {
    who: Who,
    level: Option<AccessLevel>,
    on: Before,
}

/// Somebody who is about to be able to do more or less.
#[derive(Debug)]
pub(crate) struct BeforePerson {
    who: Who,
    lists: Lists,
    /// Those that the caller could see something with.
    seen: BTreeSet<Uuid>,
    /// Whoever is in their private space, if they have one.
    home: Option<(AccessListId, People)>,
}

/// What was below a page that is deleted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Doomed {
    pub(crate) gone: usize,
    pub(crate) keeps_some: bool,
    /// Of what is gone. Nobody looks if nobody has to approve it.
    pub(crate) readers: Readers,
}

/// Which group somebody goes into, or out of.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Turn {
    In,
    Out,
}

fn number(count: usize) -> Result<u32, DbError> {
    u32::try_from(count).map_err(|error| DbError::Internal(error.into()))
}

/// Whether there are live pages below one that the caller cannot see.
pub(crate) async fn hides_some_below(tx: &mut WorkspaceTx, page: PageId) -> Result<bool, DbError> {
    let below = below(tx, page, Along::All { root: None }).await?;
    Ok(below.hidden != Hidden::Nothing)
}

impl WorkspaceTx {
    /// Text goes to a page, or to the top of a space. Its readers stay the same.
    pub(crate) async fn tell_writing(
        &mut self,
        space: SpaceId,
        page: Option<PageId>,
    ) -> Result<(), DbError> {
        if !self.needs_approval() {
            return Ok(());
        }
        let list = match page {
            Some(page) => spot_of(self, page).await?.list(),
            None => stored_list(self, space, None).await?,
        };
        let deed = Deed::Write {
            to: place_of(self, (space, page)).await?,
            readers: Readers::of(&people_on(self, list).await?),
        };
        self.tell(deed);
        Ok(())
    }

    /// A page, and all that goes along when it is moved or put in the trash. For one in the trash, `root` is
    /// what took it there.
    pub(crate) async fn look_at_page(
        &mut self,
        page: PageId,
        root: Option<PageId>,
    ) -> Result<Option<Before>, DbError> {
        self.look(page, Along::All { root }).await
    }

    /// A page, and those below that are read by the same people.
    pub(crate) async fn look_at_readers(
        &mut self,
        page: PageId,
    ) -> Result<Option<Before>, DbError> {
        self.look(page, Along::Followers).await
    }

    async fn look(&mut self, page: PageId, along: Along) -> Result<Option<Before>, DbError> {
        if !self.needs_approval() {
            return Ok(None);
        }
        let spot = spot_of(self, page).await?;
        let (space, _) = spot.container();
        let below = below(self, page, along).await?;
        Ok(Some(Before {
            thing: Thing {
                place: place_of(self, (space, Some(page))).await?,
                below: below.seen,
                hidden: below.hidden,
            },
            people: people_on(self, spot.list()).await?,
            lists: below.lists,
        }))
    }

    pub(crate) async fn look_at_space(
        &mut self,
        space: SpaceId,
    ) -> Result<Option<Before>, DbError> {
        if !self.needs_approval() {
            return Ok(None);
        }
        let list = stored_list(self, space, None).await?;
        Ok(Some(Before {
            thing: Thing {
                place: place_of(self, (space, None)).await?,
                below: 0,
                hidden: Hidden::Nothing,
            },
            people: people_on(self, list).await?,
            lists: Vec::new(),
        }))
    }

    /// Where a page is now, and who reads it there.
    async fn now(&mut self, page: PageId) -> Result<(Place, People), DbError> {
        let spot = spot_of(self, page).await?;
        let to = place_of(self, spot.container()).await?;
        let people = people_on(self, spot.list()).await?;
        Ok((to, people))
    }

    /// Those who read one of the pages that went along with `page`, and not `page` itself, which `people` do.
    async fn only_below(&mut self, page: PageId, people: &People) -> Result<Readers, DbError> {
        let below = below(self, page, Along::All { root: None }).await?;
        let mut all = people_on_any(self, &below.lists).await?;
        all.retain(|id, _| !people.contains_key(id));
        Ok(Readers::of(&all))
    }

    pub(crate) async fn tell_move(
        &mut self,
        page: PageId,
        before: Option<Before>,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            let (to, now) = self.now(page).await?;
            let only_below = self.only_below(page, &now).await?;
            self.tell(Deed::Move {
                readers: Change::between(&before.people, &now),
                page: before.thing,
                to,
                only_below,
            });
        }
        Ok(())
    }

    pub(crate) async fn tell_restore(
        &mut self,
        page: PageId,
        before: Option<Before>,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            let (to, now) = self.now(page).await?;
            let only_below = self.only_below(page, &now).await?;
            self.tell(Deed::Restore {
                readers: Change::between(&before.people, &now),
                page: before.thing,
                to,
                only_below,
            });
        }
        Ok(())
    }

    /// `copied` of the pages below went along, and `left_out` stand alone and did not.
    pub(crate) async fn tell_copy(
        &mut self,
        copy: PageId,
        before: Option<Before>,
        (copied, left_out): (usize, usize),
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            let (to, people) = self.now(copy).await?;
            self.tell(Deed::Copy {
                from: Thing {
                    below: number(copied)?,
                    hidden: Hidden::Nothing,
                    ..before.thing
                },
                left_out: number(left_out)?,
                to,
                readers: Readers::of(&people),
            });
        }
        Ok(())
    }

    /// `count` files of the page `from` are on the page `to` as well.
    pub(crate) async fn tell_files(
        &mut self,
        from: PageId,
        to: PageId,
        count: usize,
    ) -> Result<(), DbError> {
        if !self.needs_approval() {
            return Ok(());
        }
        let (above, _) = spot_of(self, from).await?.container();
        let from = place_of(self, (above, Some(from))).await?;
        let spot = spot_of(self, to).await?;
        let people = people_on(self, spot.list()).await?;
        let to = place_of(self, (spot.container().0, Some(to))).await?;
        self.tell(Deed::CopyFiles {
            count: number(count)?,
            from,
            to,
            readers: Readers::of(&people),
        });
        Ok(())
    }

    pub(crate) async fn tell_trash(&mut self, before: Option<Before>) -> Result<(), DbError> {
        if let Some(Before {
            thing,
            mut people,
            lists,
        }) = before
        {
            people.extend(people_on_any(self, &lists).await?);
            self.tell(Deed::Trash {
                readers: Readers::of(&people),
                page: thing,
            });
        }
        Ok(())
    }

    /// Everybody who reads one of these pages, before they are deleted.
    pub(crate) async fn look_at_readers_of(&mut self, pages: &[Uuid]) -> Result<Readers, DbError> {
        if !self.needs_approval() {
            return Ok(Readers::default());
        }
        let lists = lists_of_pages(self, pages).await?;
        Ok(Readers::of(&people_on_any(self, &lists).await?))
    }

    pub(crate) fn tell_delete(
        &mut self,
        before: Option<Before>,
        below: Doomed,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            self.tell(Deed::DeletePage {
                readers: below.readers,
                page: Thing {
                    below: number(below.gone)?,
                    hidden: Hidden::Nothing,
                    ..before.thing
                },
                keeps_some: below.keeps_some,
            });
        }
        Ok(())
    }

    /// `list` is the one that decides about `on` now.
    pub(crate) async fn look_at_share(
        &mut self,
        on: Option<Before>,
        list: AccessListId,
        grantee: Grantee,
    ) -> Result<Option<BeforeShare>, DbError> {
        let Some(on) = on else {
            return Ok(None);
        };
        Ok(Some(BeforeShare {
            who: who(self, grantee).await?,
            level: level_on(self, list, grantee).await?,
            on,
        }))
    }

    /// `list` is the one that decides now, which may be another one than before.
    pub(crate) async fn tell_share(
        &mut self,
        before: Option<BeforeShare>,
        list: AccessListId,
        grantee: Grantee,
    ) -> Result<(), DbError> {
        if let Some(BeforeShare { who, level, on }) = before {
            let now = people_on(self, list).await?;
            let deed = Deed::Share {
                who,
                before: level,
                after: level_on(self, list, grantee).await?,
                readers: Change::between(&on.people, &now),
                on: on.thing,
            };
            self.tell(deed);
        }
        Ok(())
    }

    pub(crate) async fn tell_list(
        &mut self,
        before: Option<Before>,
        list: AccessListId,
        to: SharingMode,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            let now = people_on(self, list).await?;
            self.tell(Deed::ChangeList {
                to,
                readers: Change::between(&before.people, &now),
                page: before.thing,
            });
        }
        Ok(())
    }

    pub(crate) async fn tell_new_space(
        &mut self,
        name: &SpaceName,
        everyone: Option<AccessLevel>,
        list: AccessListId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let people = people_on(self, list).await?;
            self.tell(Deed::NewSpace {
                name: name.clone(),
                everyone,
                readers: Readers::of(&people),
            });
        }
        Ok(())
    }

    pub(crate) async fn tell_space_gone(
        &mut self,
        space: SpaceId,
        list: AccessListId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let people = people_on(self, list).await?;
            let deed = Deed::DeleteSpace {
                name: space_label(self, space).await?,
                readers: Readers::of(&people),
            };
            self.tell(deed);
        }
        Ok(())
    }

    /// The names of groups are seen by everybody but guests, and that of the workspace by all. A new tag
    /// is on no page yet, where guests could see it.
    pub(crate) async fn tell_name(&mut self, of: Named) -> Result<(), DbError> {
        if self.needs_approval() {
            let all = members(self, None).await?;
            let seen_by = match of {
                Named::Workspace(_) => all,
                Named::Group(_) | Named::NewGroup | Named::NewTag => Readers {
                    people: all.people.saturating_sub(all.guests),
                    guests: 0,
                },
            };
            self.tell(Deed::Name { of, seen_by });
        }
        Ok(())
    }

    pub(crate) fn tell_rebuild(&mut self) {
        self.tell(Deed::RebuildSearch);
    }

    pub(crate) async fn tell_new_tag(&mut self) -> Result<(), DbError> {
        self.tell_name(Named::NewTag).await
    }

    /// Before it gets another name or colour.
    pub(crate) async fn tell_tag_edit(
        &mut self,
        tag: TagId,
        edit: &TagEdit,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (name, seen_by) = (label_of_tag(self, tag).await?, who_sees(self, tag).await?);
            self.tell(match edit {
                TagEdit::Rename { .. } => Deed::RenameTag { tag: name, seen_by },
                TagEdit::SetColor { .. } => Deed::ColorTag { tag: name, seen_by },
            });
        }
        Ok(())
    }

    /// Before it is deleted.
    pub(crate) async fn tell_tag_gone(&mut self, tag: TagId) -> Result<(), DbError> {
        if self.needs_approval() {
            let pages = pages_with(self, tag).await?;
            let tag = label_of_tag(self, tag).await?;
            self.tell(Deed::DeleteTag { tag, pages });
        }
        Ok(())
    }

    pub(crate) async fn tell_tagging(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (tag, to, readers) = self.tag_and_page(tag, space, page).await?;
            self.tell(Deed::TagPage { tag, to, readers });
        }
        Ok(())
    }

    /// Before it is taken off.
    pub(crate) async fn tell_untagging(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(), DbError> {
        if self.needs_approval() {
            let (tag, from, readers) = self.tag_and_page(tag, space, page).await?;
            self.tell(Deed::UntagPage { tag, from, readers });
        }
        Ok(())
    }

    async fn tag_and_page(
        &mut self,
        tag: TagId,
        space: SpaceId,
        page: PageId,
    ) -> Result<(Label<TagName>, Place, Readers), DbError> {
        let tag = label_of_tag(self, tag).await?;
        let list = spot_of(self, page).await?.list();
        let readers = Readers::of(&people_on(self, list).await?);
        Ok((tag, place_of(self, (space, Some(page))).await?, readers))
    }

    /// Before it gets another name.
    pub(crate) async fn tell_group_name(&mut self, group: GroupId) -> Result<(), DbError> {
        if self.needs_approval() {
            let of = Named::Group(label_of_group(self, group).await?);
            self.tell_name(of).await?;
        }
        Ok(())
    }

    pub(crate) async fn look_at_person(
        &mut self,
        user: UserId,
    ) -> Result<Option<BeforePerson>, DbError> {
        if !self.needs_approval() {
            return Ok(None);
        }
        let home = match private_list(self, user).await? {
            Some(list) => Some((list, people_on(self, list).await?)),
            None => None,
        };
        Ok(Some(BeforePerson {
            who: who(self, Grantee::User { user_id: user }).await?,
            lists: lists_of(self, user).await?,
            seen: seen_lists(self).await?,
            home,
        }))
    }

    /// What somebody can open now, among what the caller could see before, and what they can see now: the
    /// change may be about the caller as well.
    async fn opens_now(
        &mut self,
        user: UserId,
        before: &Lists,
        mut seen: BTreeSet<Uuid>,
    ) -> Result<Opens, DbError> {
        let now = lists_of(self, user).await?;
        seen.extend(seen_lists(self).await?);
        opens(self, before, &now, &seen).await
    }

    pub(crate) async fn tell_group(
        &mut self,
        before: Option<BeforePerson>,
        user: UserId,
        group: GroupId,
        turn: Turn,
    ) -> Result<(), DbError> {
        if let Some(BeforePerson {
            who, lists, seen, ..
        }) = before
        {
            let change = InGroup {
                who,
                group: label_of_group(self, group).await?,
                people: members(self, Some(group)).await?,
                opens: self.opens_now(user, &lists, seen).await?,
            };
            self.tell(match turn {
                Turn::In => Deed::JoinGroup(change),
                Turn::Out => Deed::LeaveGroup(change),
            });
        }
        Ok(())
    }

    /// Before it is deleted: nothing is left of it afterwards.
    pub(crate) async fn tell_group_gone(&mut self, group: GroupId) -> Result<(), DbError> {
        if self.needs_approval() {
            let deed = Deed::DeleteGroup {
                group: label_of_group(self, group).await?,
                people: members(self, Some(group)).await?,
                shared: lists_with(self, group).await?,
            };
            self.tell(deed);
        }
        Ok(())
    }

    /// Who of `people` is not in the private space of `owner` any more.
    async fn returned(
        &mut self,
        owner: UserId,
        list: AccessListId,
        mut people: People,
    ) -> Result<Option<Returned>, DbError> {
        let now = people_on(self, list).await?;
        people.retain(|id, _| *id != owner.0 && !now.contains_key(id));
        let caller = self.scope().user_id().0;
        Ok((!people.is_empty()).then(|| Returned {
            from: Readers::of(&people),
            from_the_caller: people.contains_key(&caller),
        }))
    }

    pub(crate) async fn tell_role(
        &mut self,
        before: Option<BeforePerson>,
        user: UserId,
        to: WorkspaceRole,
    ) -> Result<(), DbError> {
        if let Some(BeforePerson {
            who,
            lists,
            seen,
            home,
        }) = before
        {
            let opens = self.opens_now(user, &lists, seen).await?;
            let returned = match home {
                Some((list, people)) => self.returned(user, list, people).await?,
                None => None,
            };
            self.tell(Deed::ChangeRole {
                who,
                to,
                opens,
                returned,
            });
        }
        Ok(())
    }
}
