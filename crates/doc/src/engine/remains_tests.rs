use super::*;
use crate::engine::client::ClientId;

fn remains() -> Remains {
    Remains::new(UnseenText {
        client: ClientId::new(7).unwrap(),
        clocks: vec![4..7, 20..22, 8..9],
        text: "abc\u{1f600}d".to_owned(),
        element: None,
        block: None,
        after: None,
    })
}

#[test]
fn parts_go_and_the_text_stays_where_it_is() {
    let mut remains = remains();
    let other = remains.clone();
    let clocks = [0..5, 6..9, 30..40];
    assert_eq!(remains.among(&clocks), [4..5, 6..7, 8..9]);
    assert_eq!(remains.units(&clocks), [0..1, 2..3, 5..6]);
    remains.take_out(&clocks);
    assert_eq!(remains.among(&clocks), []);
    assert_eq!(remains.text().text, "b\u{1f600}");
    assert_eq!(remains.text().clocks, [5..6, 20..22]);
    // Where it was is asked of the text as it was in the beginning.
    assert_eq!(remains.units(&clocks), [0..1, 2..3, 5..6]);
    assert_eq!(other.text(), *remains.original());
    assert!(std::ptr::eq(other.original(), remains.original()));

    remains.take_out(&[5..6, 20..21]);
    assert!(!remains.is_empty());
    remains.take_out(std::slice::from_ref(&(0..100)));
    remains.take_out(std::slice::from_ref(&(0..100)));
    assert!(remains.is_empty());
    assert_eq!(remains.text().text, "");
}

#[test]
fn what_is_gone_takes_memory_as_well() {
    let clocks = std::iter::once(0..1_000).collect();
    let text = UnseenText {
        text: "a".repeat(1_000),
        clocks,
        ..remains().text()
    };
    let mut remains = Remains::new(text);
    let before = remains.bytes();
    assert!(before >= 1_000);
    for clock in 0..400 {
        remains.take_out(std::slice::from_ref(&(2 * clock..2 * clock + 1)));
    }
    assert!(remains.bytes() >= before + 400 * size_of::<Range<u64>>());
}

#[test]
fn it_knows_what_it_has_ever_had() {
    let mut remains = remains();
    let one = |clock: u64| std::iter::once(clock..clock + 1).collect::<Vec<_>>();
    assert!(remains.had(&one(6)) && !remains.had(&[0..4, 7..8, 9..20]));
    remains.take_out(std::slice::from_ref(&(0..100)));
    assert!(remains.is_empty() && remains.had(&one(4)));
}
