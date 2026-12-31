use serde_json::json;

use super::*;
use crate::{PropertyId, ValueChange};

#[test]
fn a_row_goes_to_the_end_unless_somebody_says_where() {
    let (database, other) = (PageId::generate(), PageId::generate());
    let draft = |body| RowDraft::read(serde_json::from_value(body).unwrap(), database);
    let parent = ParentRef::Page { page_id: database };
    let last = draft(json!({ "title": "Weed the beds" })).unwrap();
    assert_eq!(
        (last.place, last.values.len()),
        (NewPlace::last_in(parent), 0)
    );
    let after = draft(json!({ "title": "", "after_page_id": other, "values": { "Paid": true } }));
    let after = after.unwrap();
    // It goes nowhere if that row is in another database.
    let is_within =
        |place| matches!(place, NewPlace::NextTo { within: Some(it), .. } if it == parent);
    assert!(is_within(after.place), "{:?}", after.place);
    assert_eq!(after.values.len(), 1);
    let both = draft(json!({ "title": "", "after_page_id": other, "position": "last" }));
    assert_eq!(both.unwrap_err().field, "position");
}

#[test]
fn what_a_row_was_moves_it_back() {
    let (database, other) = (PageId::generate(), PageId::generate());
    let moved = |was: Option<RowWas>| {
        let request = serde_json::to_value(was.unwrap()).unwrap();
        RowMove::read(&serde_json::from_value(request).unwrap(), database).unwrap()
    };
    assert_eq!(RowWas::new(None, None), None);
    let first = moved(RowWas::new(None, Some(None)));
    let parent = ParentRef::Page { page_id: database };
    assert_eq!(first.place, Some(NewPlace::first_in(parent)));
    let mut values = ValuesWere::default();
    values.note(
        PropertyId::generate(),
        SaidValue::Ticked(true),
        SaidValue::none(),
    );
    let both = moved(RowWas::new(values.if_any(), Some(Some(other))));
    assert!(matches!(both.place, Some(NewPlace::NextTo { page_id, .. }) if page_id == other));
    let [edit] = <[_; 1]>::try_from(both.values).unwrap();
    assert_eq!(edit.change, ValueChange::Set(SaidValue::Ticked(true)));
    let nothing = RowMove::read(&serde_json::from_value(json!({})).unwrap(), database);
    assert_eq!(nothing.unwrap_err().field, "values");
}

#[test]
fn some_rows_change_together_each_once() {
    let page = PageId::generate();
    let row = json!({ "page_id": page, "values": { "Status": "Doing" } });
    let read = |rows| {
        let body = json!({ "rows": rows });
        serde_json::from_value::<ChangeRows>(body).map(|it| it.read())
    };
    assert_eq!(read(json!([row])).unwrap().unwrap().len(), 1);
    let twice = read(json!([row, row])).unwrap().unwrap_err();
    assert_eq!(twice.field(), "rows[1].page_id");
    let silent = read(json!([row, { "page_id": PageId::generate() }]))
        .unwrap()
        .unwrap_err();
    assert_eq!(silent.field(), "rows[1].values");
    assert!(read(json!([])).is_err());
    assert!(read(json!(vec![row; 101])).is_err());
}

#[test]
fn what_several_rows_were_is_one_request() {
    let (one, other) = (PageId::generate(), PageId::generate());
    let mut were = ValuesWere::default();
    were.note(
        PropertyId::generate(),
        SaidValue::none(),
        SaidValue::Ticked(true),
    );
    let changed = |id, was| ChangedValues {
        id,
        values: Vec::new(),
        was,
    };
    let answer = ChangedRows::from(vec![changed(one, None), changed(other, were.if_any())]);
    assert_eq!(answer.rows.len(), 2);
    let undo = answer.was.unwrap().read().unwrap();
    assert_eq!(undo.len(), 1);
    assert_eq!((undo[0].0, undo[0].1.len()), (other, 1));
    assert!(undo[0].1[0].expected.is_some());
    assert_eq!(ChangedRows::from(vec![changed(one, None)]).was, None);
}
