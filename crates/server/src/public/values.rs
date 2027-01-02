//! The values of a page as a visitor gets them.
//!
//! What the database gives has only what the link shows (`crates/db/src/properties/visited.rs`). One thing is left for here, where the
//! address of this server is known: one that leads into it says something about a workspace, and leads a visitor nowhere.

use zettel_api::{LinkHref, LinkTarget, PublicValue};

use super::text::leads_inside;

/// Whether a visitor gets this value.
pub(super) fn is_for_visitors(value: &PublicValue, origin: &str) -> bool {
    match value {
        PublicValue::Url { url } => leads_outside(url, origin),
        PublicValue::Text { .. }
        | PublicValue::Number { .. }
        | PublicValue::Checkbox { .. }
        | PublicValue::Date { .. }
        | PublicValue::Select { .. }
        | PublicValue::MultiSelect { .. }
        | PublicValue::Tags { .. }
        | PublicValue::Person { .. }
        | PublicValue::Relation { .. } => true,
    }
}

fn leads_outside(url: &LinkHref, origin: &str) -> bool {
    match url.target() {
        LinkTarget::Page(_) | LinkTarget::File(_) => false,
        LinkTarget::Web(address) => !leads_inside(address, origin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_on_this_server_is_no_value_for_a_visitor() {
        let is_given = |url: &str| {
            let url = LinkHref::try_from(url.to_owned()).unwrap();
            is_for_visitors(&PublicValue::Url { url }, "https://notes.example.org")
        };
        assert!(is_given("https://example.org/w/family"));
        assert!(is_given("mailto:office@example.org"));
        assert!(is_given("https://notes.example.org/shared/abc"));
        assert!(!is_given("https://notes.example.org/w/family"));
        assert!(!is_given(
            "zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120002"
        ));
    }
}
