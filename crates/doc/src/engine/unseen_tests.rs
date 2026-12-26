use super::{Erased, UnseenText};
use crate::engine::client::ClientId;
use crate::engine::clocks::Clocks;
use crate::engine::ranges::{Ranges, union};

fn piece() -> UnseenText {
    UnseenText {
        client: ClientId::new(7).unwrap(),
        clocks: vec![4..7, 20..22, 8..9],
        text: "abc\u{1f600}d".to_owned(),
        element: None,
        block: None,
        after: None,
    }
}

fn erased(ranges: &Ranges) -> Erased {
    let mut clocks = Clocks::default();
    clocks.raise(7, 100);
    clocks.raise(8, 100);
    Erased::find(ranges, &Ranges::new(), &clocks)
}

#[test]
fn what_its_author_erases_is_taken_out_of_a_piece() {
    let mut text = piece();
    assert_eq!(text.clock(), 4);
    assert!(!text.erase(&Erased::default()));
    assert!(!text.erase(&erased(&union([(8, 0..100), (7, 7..8), (7, 22..90)]))));
    assert_eq!(text, piece());

    assert!(text.erase(&erased(&union([(7, 4..5), (7, 6..7), (7, 20..22)]))));
    assert_eq!((text.text.as_str(), text.clock()), ("bd", 5));
    assert_eq!(text.clocks, [5..6, 8..9]);

    assert!(text.erase(&erased(&union([(7, 0..100)]))));
    assert_eq!((text.text.as_str(), text.clocks.len()), ("", 0));
}

#[test]
fn only_what_was_there_and_dead_is_erased() {
    let named = union([(7, 2..6), (8, 0..3), (9, 0..4)]);
    let mut clocks = Clocks::default();
    clocks.raise(7, 5);
    clocks.raise(8, 3);
    let erased = Erased::find(&named, &union([(7, 3..4), (8, 0..9)]), &clocks);
    assert_eq!(erased, Erased(union([(7, 2..3), (7, 4..5)])));
    let has = |client, clock| erased.contains(ClientId::new(client).unwrap(), clock);
    assert!(has(7, 4) && !has(7, 3) && !has(7, 5) && !has(8, 0) && !has(9, 0));
}

/// Whoever keeps many texts asks this about each, and changes only the ones concerned.
#[test]
fn a_deletion_touches_a_text_when_it_has_one_of_its_clocks() {
    for (ranges, touches) in [
        (
            union([(7, 0..4), (7, 7..8), (7, 9..20), (7, 22..90)]),
            false,
        ),
        (union([(8, 0..100)]), false),
        (union([(7, 6..7)]), true),
        (union([(7, 0..2), (7, 8..9)]), true),
        (union([(7, 0..100)]), true),
    ] {
        assert_eq!(erased(&ranges).touches(&piece()), touches, "{ranges:?}");
        assert_eq!(piece().erase(&erased(&ranges)), touches, "{ranges:?}");
    }
}
