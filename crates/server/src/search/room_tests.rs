use std::time::Duration;

use futures_util::FutureExt as _;
use tokio::time::timeout;

use super::*;

#[test]
fn a_server_with_little_memory_writes_in_small_parts_and_has_some_left() {
    for (mib, size) in [(38, Size::SMALL), (153, Size::SMALL), (614, Size::USUAL)] {
        assert_eq!(Size::within(mib * MIB), size, "{mib}");
    }
    assert_eq!(WritersRoom::new(None).size, Size::USUAL);
}

/// Whoever has nothing yet waits, and whoever has a place hears of it: also when it is a page that needs the memory.
#[tokio::test(start_paused = true)]
async fn a_place_comes_with_its_memory() {
    const A_MOMENT: Duration = Duration::from_millis(1);
    let jobs = Jobs::new(2 * Size::SMALL.takes() + 5 * MIB);
    let room = WritersRoom::new(Some(jobs.clone()));
    let places = [room.free().unwrap(), room.free().unwrap()];
    assert!(room.free().is_none());
    assert!(!room.is_wanted() && timeout(A_MOMENT, room.wanted()).await.is_err());
    let page = jobs.claim_bytes(20 * MIB);
    let give = async {
        room.wanted().await;
        assert!(room.is_wanted());
        drop(places);
    };
    let (page, ()) = tokio::join!(page, give);
    // The page came first, and there is one more writer beside it.
    let place = room.place().now_or_never().unwrap().unwrap();
    assert!(room.place().now_or_never().is_none());
    drop((page, place));
    room.place().await.unwrap();
}
