use super::{Mark, MarkName};
use crate::engine::value::AttrValue;

#[test]
fn the_type_of_a_mark_is_its_name_without_the_hash() {
    let name = |name: &str| MarkName::stored(name.to_owned());
    assert_eq!(name("bold").mark_type(), "bold");
    assert_eq!(name("comment--mFlT1Q5S").mark_type(), "comment");
    assert_eq!(MarkName::plain("bold").as_str(), "bold");
}

/// The order of the attributes and the ones that are `null` are part of the hash.
#[test]
fn the_name_depends_on_all_that_y_tiptap_hashes() {
    let name = |attributes: &[_]| MarkName::overlapping("m", attributes);
    let names = [
        name(&[]),
        name(&[("a", Some("1")), ("b", None)]),
        name(&[("b", None), ("a", Some("1"))]),
        name(&[("a", Some("1"))]),
    ];
    for (index, one) in names.iter().enumerate() {
        assert_eq!(one.as_str().len(), "m--".len() + 8);
        assert!(!names[..index].contains(one));
    }
}

#[test]
fn a_mark_holds_the_attributes_it_is_named_after() {
    let mark = Mark::overlapping("comment", &[("threadId", Some("t")), ("by", None)]);
    assert_eq!(mark.attributes["threadId"], AttrValue::from("t"));
    assert_eq!(mark.attributes["by"], AttrValue::Null);
}
