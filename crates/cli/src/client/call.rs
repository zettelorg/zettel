//! Calls that a command written by hand makes: the route by its id, the types from `crates/api`.

use std::fmt;
use std::marker::PhantomData;

/// A route that takes `B` and answers `A`; `()` for nothing.
pub(crate) struct Call<B, A> {
    pub(crate) id: &'static str,
    types: PhantomData<fn(B) -> A>,
}

impl<B, A> fmt::Debug for Call<B, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Call({})", self.id)
    }
}

/// Declares the calls, and compares each with the document in a test. There is no other way to make one.
macro_rules! calls {
    ($($name:ident: $body:ty => $answer:ty = $id:literal;)+) => {
        $(pub(crate) const $name: Call<$body, $answer> = Call { id: $id, types: PhantomData };)+

        #[cfg(test)]
        mod tests {
            use super::fits::{Wire, assert_fits};

            #[test]
            fn every_call_fits_its_operation() {
                let catalog = crate::document::catalog().unwrap();
                $(assert_fits(&catalog, $id, <$body as Wire>::name(), <$answer as Wire>::name());)+
            }
        }
    };
}

calls! {
    GET_INFO: () => zettel_api::Info = "get_info";
    GET_SESSION: () => zettel_api::SessionState = "get_session";
    GET_TOKEN: () => zettel_api::CurrentToken = "get_token";
    GET_PAGE: () => zettel_api::Page = "get_page";
    GET_IMPORT: () => zettel_api::Import = "get_import";
    GET_EXPORT_STATE: () => zettel_api::LastExport = "get_export_state";
    START_SESSION: zettel_api::LoginRequest => zettel_api::Me = "start_session";
    END_SESSION: () => () = "end_current_session";
}

#[cfg(test)]
mod fits {
    use zettel_ops::{Answer, Body, Catalog};

    /// What the document calls a type.
    pub(super) trait Wire {
        fn name() -> Option<String>;
    }

    impl Wire for () {
        fn name() -> Option<String> {
            None
        }
    }

    macro_rules! wire {
        ($($type:ident)+) => {
            $(impl Wire for zettel_api::$type {
                fn name() -> Option<String> {
                    Some(<Self as utoipa::ToSchema>::name().into_owned())
                }
            })+
        };
    }
    wire! { CurrentToken Import Info LastExport LoginRequest Me Page SessionState }

    pub(super) fn assert_fits(
        catalog: &Catalog,
        id: &str,
        sends: Option<String>,
        gets: Option<String>,
    ) {
        let operation = catalog
            .find(id)
            .unwrap_or_else(|| panic!("no operation {id}"));
        let body = match &operation.body {
            Body::None => None,
            Body::Json(schema) => Some(schema),
            Body::Bytes => panic!("{id} takes bytes"),
        };
        let answer = match &operation.answer {
            Answer::Nothing => None,
            Answer::Json(shape) => Some(shape.schema().name().to_owned()),
            Answer::Bytes(_) | Answer::Events(_) | Answer::Socket | Answer::Redirect => {
                panic!("{id} has no JSON")
            }
        };
        let body = body.map(|schema| schema.name().to_owned());
        assert_eq!((sends, gets), (body, answer), "{id}");
    }
}
