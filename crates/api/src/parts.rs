//! Every answer that is a list has one shape: `{ "items": […], "next": … }`, with whatever else it says beside those.
//! `wire_list!` makes each of them. A list that can be long comes in parts: whoever wants the next one sends what
//! `next` says as `after`, and can say with `limit` how many items a part has. That is [`PartOf`], the same for every
//! list. A list that always comes whole has a `next` too, which is `null` ([`NoNext`]), so a program reads both in the
//! same way.
//!
//! `zettel-ops` holds every route to this, and names one that answers in another way.

use std::fmt;
use std::marker::PhantomData;

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::openapi::path::{Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{AllOfBuilder, ObjectBuilder, Type};
use utoipa::openapi::{Ref, RefOr, Required, Schema};
use utoipa::{IntoParams, PartialSchema, ToSchema};

use crate::blocks::small_number;

small_number! {
    /// How many items one part of a list has at most. How many a list gives at once is said where it is asked for.
    ListLimit(u16, "u16"), "the limit of a list", 1..=5000
}

/// Always `null`: the list is whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub struct NoNext;

impl PartialSchema for NoNext {
    fn schema() -> RefOr<Schema> {
        let null = ObjectBuilder::new().schema_type(Type::Null);
        let null = null.description(Some("Always `null`: the list is whole."));
        RefOr::T(Schema::Object(null.build()))
    }
}

impl ToSchema for NoNext {}

/// An answer that is one part of a list. Only `wire_list!` says that a type is one.
pub trait InParts {
    /// Where the list goes on. Nobody but the server has to know what is in it.
    type Cursor;

    /// The most items that one part has.
    const MOST: u16;

    /// How many it has if nobody says how many.
    const USUAL: u16;
}

/// Why nobody gets so many items at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the limit of this list must be 1 to {most}")]
pub struct WrongLimit {
    most: u16,
}

/// How many items a part of `List` has at most: always a number that this list gives.
pub struct Limit<List> {
    count: u16,
    list: PhantomData<fn() -> List>,
}

impl<List: InParts> Limit<List> {
    /// The most that somebody can ask for.
    pub const MOST: Self = Self::of(List::MOST);

    /// What it is if nobody asks for a number.
    pub const USUAL: Self = Self::of(List::USUAL);

    /// For the server itself, where one is enough.
    pub const ONE: Self = Self::of(1);

    const fn of(count: u16) -> Self {
        Self {
            count,
            list: PhantomData,
        }
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.count
    }

    /// The same number for this list, for whoever has it from elsewhere. In a query it is read as this type.
    ///
    /// # Errors
    ///
    /// If this list does not give so many at once.
    pub fn read(said: Option<ListLimit>) -> Result<Self, WrongLimit> {
        said.map_or(Ok(Self::USUAL), |limit| Self::fitting(limit.get()))
    }

    fn fitting(count: u16) -> Result<Self, WrongLimit> {
        if (1..=List::MOST).contains(&count) {
            Ok(Self::of(count))
        } else {
            Err(WrongLimit { most: List::MOST })
        }
    }
}

impl<List: InParts> Default for Limit<List> {
    fn default() -> Self {
        Self::USUAL
    }
}

impl<List> Clone for Limit<List> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<List> Copy for Limit<List> {}

impl<List> PartialEq for Limit<List> {
    fn eq(&self, other: &Self) -> bool {
        self.count == other.count
    }
}

impl<List> Eq for Limit<List> {}

impl<List> fmt::Debug for Limit<List> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Limit").field(&self.count).finish()
    }
}

impl<'de, List: InParts> Deserialize<'de> for Limit<List> {
    fn deserialize<D: Deserializer<'de>>(said: D) -> Result<Self, D::Error> {
        // Not as a `ListLimit`, which would name the bounds of all lists and not those of this one.
        let count = Option::<u16>::deserialize(said)?;
        let limit = count.map_or(Ok(Self::USUAL), Self::fitting);
        limit.map_err(serde::de::Error::custom)
    }
}

const AFTER: &str = "after";
const LIMIT: &str = "limit";

/// Which part of a list somebody wants: `?after=` and `?limit=`. The default is the first part.
#[derive(Deserialize)]
#[serde(bound(deserialize = "List: InParts, List::Cursor: Deserialize<'de>"))]
pub struct PartOf<List: InParts> {
    /// Behind what it begins. `None` for the first part.
    pub after: Option<List::Cursor>,
    #[serde(default)]
    pub limit: Limit<List>,
}

impl<List: InParts> PartOf<List> {
    /// The part that follows `after`, of the usual size.
    #[must_use]
    pub fn behind(after: Option<List::Cursor>) -> Self {
        Self {
            after,
            limit: Limit::USUAL,
        }
    }
}

impl<List: InParts> Default for PartOf<List> {
    fn default() -> Self {
        Self::behind(None)
    }
}

impl<List: InParts<Cursor: Clone>> Clone for PartOf<List> {
    fn clone(&self) -> Self {
        Self {
            after: self.after.clone(),
            limit: self.limit,
        }
    }
}

impl<List: InParts<Cursor: Copy>> Copy for PartOf<List> {}

impl<List: InParts<Cursor: fmt::Debug>> fmt::Debug for PartOf<List> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartOf")
            .field(AFTER, &self.after)
            .field(LIMIT, &self.limit)
            .finish()
    }
}

/// What the document says about the two parameters, with the numbers of this list.
impl<List: InParts<Cursor: ToSchema>> IntoParams for PartOf<List> {
    fn into_params(_: impl Fn() -> Option<ParameterIn>) -> Vec<Parameter> {
        let parameter = |name: &str, schema: RefOr<Schema>, description: String| {
            ParameterBuilder::new()
                .name(name)
                .parameter_in(ParameterIn::Query)
                .required(Required::False)
                .description(Some(description))
                .schema(Some(schema))
                .build()
        };
        let (most, usual) = (List::MOST, List::USUAL);
        let after = "The `next` of the part before; left out for the first part".to_owned();
        let limit = format!("How many items at most, 1 to {most}; {usual} if it is left out");
        vec![
            parameter(AFTER, named(&<List::Cursor as ToSchema>::name()), after),
            parameter(LIMIT, up_to(most), limit),
        ]
    }
}

fn named(schema: &str) -> RefOr<Schema> {
    RefOr::Ref(Ref::from_schema_name(schema))
}

/// A [`ListLimit`] that is no larger than `most`. Its own bound is the one of the longest part of any list.
fn up_to(most: u16) -> RefOr<Schema> {
    let bound = ObjectBuilder::new().schema_type(Type::Integer);
    let bound = bound.maximum(Some(usize::from(most)));
    let both = AllOfBuilder::new().item(named(&<ListLimit as ToSchema>::name()));
    RefOr::T(Schema::AllOf(both.item(bound).build()))
}

/// Declares an answer that is a list. What the list has beside its items stands in braces.
///
/// ```ignore
/// wire_list! {
///     /// The files of a page, oldest first.
///     FileList of StoredFile, after FileId, at most 500
/// }
/// wire_list! {
///     /// The tags of a workspace, by name.
///     TagList of Tag, whole
/// }
/// ```
///
/// With `at most 500, else 300`, a part has 300 items if nobody says how many. A list that is `whole` is made with
/// `From` if there is nothing beside its items.
macro_rules! wire_list {
    (
        $(#[$meta:meta])* $name:ident of $item:ident, after $cursor:ident, at most $most:literal
        $(, { $($(#[$about:meta])* $beside:ident: $type:ty),+ $(,)? })?
    ) => {
        $crate::parts::wire_list! {
            $(#[$meta])* $name of $item, after $cursor, at most $most, else $most
            $(, { $($(#[$about])* $beside: $type),+ })?
        }
    };
    (
        $(#[$meta:meta])* $name:ident of $item:ident, after $cursor:ident, at most $most:literal, else $usual:literal
        $(, { $($(#[$about:meta])* $beside:ident: $type:ty),+ $(,)? })?
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            $($($(#[$about])* pub $beside: $type,)+)?
            pub items: Vec<$item>,
            /// Where the list goes on: send it as `after`. `null` on the last part.
            pub next: Option<$cursor>,
        }

        impl $crate::parts::InParts for $name {
            type Cursor = $cursor;
            const MOST: u16 = $most;
            const USUAL: u16 = $usual;
        }

        const _: () = assert!(1 <= $usual && $usual <= $most && $most <= $crate::parts::ListLimit::MAX.get());
    };
    (
        $(#[$meta:meta])* $name:ident of $item:ident, whole,
        { $($(#[$about:meta])* $beside:ident: $type:ty),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            $($(#[$about])* pub $beside: $type,)+
            pub items: Vec<$item>,
            pub next: $crate::parts::NoNext,
        }
    };
    ($(#[$meta:meta])* $name:ident of $item:ident, whole) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            pub items: Vec<$item>,
            pub next: $crate::parts::NoNext,
        }

        impl From<Vec<$item>> for $name {
            fn from(items: Vec<$item>) -> Self {
                Self { items, next: $crate::parts::NoNext }
            }
        }
    };
}

pub(crate) use wire_list;

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ListLimit::export_all(config)
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
