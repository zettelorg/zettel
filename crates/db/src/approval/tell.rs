//! What functions that write call, so that a transaction knows what it does. Whatever compares two moments
//! takes what it saw at the first one ([`Before`]); without an [`Approver`](super::Approver) nobody looks,
//! and all of this does nothing.

use zettel_api::{
    AccessLevel, AccessListId, Grantee, GroupId, PageId, SharingMode, SpaceId, SpaceName, UserId,
    WorkspaceRole,
};

use super::deed::{Change, Deed, Hidden, InGroup, Named, People, Place, Readers, Thing, Who};
use super::measure::{
    Along, Lists, below, label_of_group, lists_of, lists_with, members, opens, people_on, place_of,
    space_label, spot_of, who,
};
use crate::DbError;
use crate::access::{level_on, stored_list};
use crate::write::WorkspaceTx;

/// A page or a space as it was before a change.
#[derive(Debug)]
pub(crate) struct Before {
    thing: Thing,
    people: People,
}

impl Before {
    fn readers(&self) -> Readers {
        Readers::of(&self.people)
    }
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
}

/// What was below a page that is deleted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Doomed {
    pub(crate) gone: usize,
    pub(crate) keeps_some: bool,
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
    let (_, hidden) = below(tx, page, Along::All { root: None }).await?;
    Ok(hidden != Hidden::Nothing)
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
        let (below, hidden) = below(self, page, along).await?;
        Ok(Some(Before {
            thing: Thing {
                place: place_of(self, (space, Some(page))).await?,
                below,
                hidden,
            },
            people: people_on(self, spot.list()).await?,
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
        }))
    }

    /// Where a page is now, and who reads it there.
    async fn now(&mut self, page: PageId) -> Result<(Place, People), DbError> {
        let spot = spot_of(self, page).await?;
        let to = place_of(self, spot.container()).await?;
        let people = people_on(self, spot.list()).await?;
        Ok((to, people))
    }

    pub(crate) async fn tell_move(
        &mut self,
        page: PageId,
        before: Option<Before>,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            let (to, now) = self.now(page).await?;
            self.tell(Deed::Move {
                readers: Change::between(&before.people, &now),
                page: before.thing,
                to,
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
            self.tell(Deed::Restore {
                readers: Change::between(&before.people, &now),
                page: before.thing,
                to,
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

    pub(crate) fn tell_trash(&mut self, before: Option<Before>) {
        if let Some(before) = before {
            self.tell(Deed::Trash {
                readers: before.readers(),
                page: before.thing,
            });
        }
    }

    pub(crate) fn tell_delete(
        &mut self,
        before: Option<Before>,
        below: Doomed,
    ) -> Result<(), DbError> {
        if let Some(before) = before {
            self.tell(Deed::DeletePage {
                readers: before.readers(),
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

    /// The names of groups are seen by everybody but guests, and that of the workspace by all.
    pub(crate) async fn tell_name(&mut self, of: Named) -> Result<(), DbError> {
        if self.needs_approval() {
            let all = members(self, None).await?;
            let seen_by = match of {
                Named::Workspace(_) => all,
                Named::Group(_) | Named::NewGroup => Readers {
                    people: all.people.saturating_sub(all.guests),
                    guests: 0,
                },
            };
            self.tell(Deed::Name { of, seen_by });
        }
        Ok(())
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
        Ok(Some(BeforePerson {
            who: who(self, Grantee::User { user_id: user }).await?,
            lists: lists_of(self, user).await?,
        }))
    }

    pub(crate) async fn tell_group(
        &mut self,
        before: Option<BeforePerson>,
        user: UserId,
        group: GroupId,
        turn: Turn,
    ) -> Result<(), DbError> {
        if let Some(BeforePerson { who, lists }) = before {
            let now = lists_of(self, user).await?;
            let change = InGroup {
                who,
                group: label_of_group(self, group).await?,
                people: members(self, Some(group)).await?,
                opens: opens(self, &lists, &now).await?,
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

    pub(crate) async fn tell_role(
        &mut self,
        before: Option<BeforePerson>,
        user: UserId,
        to: WorkspaceRole,
    ) -> Result<(), DbError> {
        if let Some(BeforePerson { who, lists }) = before {
            let now = lists_of(self, user).await?;
            let opens = opens(self, &lists, &now).await?;
            self.tell(Deed::ChangeRole { who, to, opens });
        }
        Ok(())
    }
}
