//! The answers to visitors, for as long as they are here.
//!
//! What makes a page takes a place and memory, and gives both back when it is made. But the answer stays here until
//! whoever asked has taken it. So it moves from the one account to the other: before the work gives its place back, the
//! answer has room among those that are on their way, and it keeps that room until the last byte is written or the visitor
//! is gone. Somebody who has no room left there is refused, and nothing waits: whoever waits would keep a place from others
//! meanwhile.
//!
//! - **Nobody can have much of it**, whatever addresses they have: a share counts for the /64 of an IPv6 address, and for
//!   the /56 and the /48 around it, which is what a provider gives to one customer. See [`Parts`].
//! - **Nobody can have it for long:** as long as an answer has room, its connection has to move ([`Haste`]).
//! - **What is larger than the share of one address has room of its own**, one at a time for each /48. It counts for all
//!   that it takes. So a few very large pages keep out others like them, and no usual page.

use std::convert::Infallible;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse as _, Response};
use futures_util::{StreamExt as _, stream};
use serde::Serialize;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::app_error::AppError;
use crate::http::fair::Key as _;
use crate::http::turns::{COME_BACK, Lanes};
use crate::http::{Haste, Network, Parts, keeping};
use crate::memory::Memory;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// What is counted. An answer takes at least one, whatever its size, because the connection takes some as well.
const UNIT: usize = 64 * KIB;

/// The room for answers that are on their way. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Unread {
    units: usize,
    /// What one visitor has of it at most.
    shares: Parts,
    usual: Arc<Semaphore>,
    by_network: Lanes<Network>,
    /// As much once more, for what is larger than a share.
    large: Arc<Semaphore>,
    large_by_network: Lanes<Network>,
}

impl Unread {
    /// A sixteenth of what the process may use, and as much for large ones.
    pub(crate) fn with(memory: Memory) -> Self {
        let units = (memory.bytes() / 16).clamp(16 * MIB, 128 * MIB) / UNIT;
        Self {
            units,
            shares: Parts::of(units),
            usual: Arc::new(Semaphore::new(units)),
            by_network: Lanes::default(),
            large: Arc::new(Semaphore::new(units)),
            large_by_network: Lanes::default(),
        }
    }

    /// Makes the answer to somebody at `network`, on the connection of `haste`. Whoever calls it gives back what the work has taken when this has
    /// returned, and not before.
    ///
    /// # Errors
    ///
    /// `rate_limited` if they have too much already that they have not taken, or all visitors together.
    pub(super) fn answer(
        &self,
        (network, haste): (Network, &Haste),
        answer: &impl Serialize,
    ) -> Result<Response, AppError> {
        let mut json =
            serde_json::to_vec(answer).map_err(|error| AppError::Internal(error.into()))?;
        json.shrink_to_fit();
        let units = json.len().div_ceil(UNIT).max(1);
        // The answer with the room that it takes, until nobody has a piece of it any more.
        let room = self.room(network, units)?;
        Ok(respond(keeping(json, (room, haste.hurry()))))
    }

    fn room(&self, network: Network, units: usize) -> Result<Vec<OwnedSemaphorePermit>, AppError> {
        let is_large = units > self.shares.nearest();
        if is_large {
            let own = self.large_by_network.lane(network.largest(), 1);
            // One that takes more than all of it goes alone.
            let units = units.min(self.units);
            return Ok(vec![take(own, 1)?, take(Arc::clone(&self.large), units)?]);
        }
        let shares = self.shares.around(network).map(|(network, share)| {
            let share = self.by_network.lane(network, share);
            take(share, units)
        });
        let mut taken = shares.collect::<Result<Vec<_>, _>>()?;
        taken.push(take(Arc::clone(&self.usual), units)?);
        Ok(taken)
    }
}

fn take(room: Arc<Semaphore>, units: usize) -> Result<OwnedSemaphorePermit, AppError> {
    let units = u32::try_from(units).map_err(|error| AppError::Internal(error.into()))?;
    let taken = room.try_acquire_many_owned(units);
    taken.map_err(|_full| AppError::RateLimited { wait: COME_BACK })
}

/// In pieces, so that something that makes others of them, such as a compression, does so while it is taken and not all
/// at once. Each piece keeps the whole.
///
/// A compression asks for one more piece after the last one, which `unfold` answers with a panic: so the end is said
/// again to whoever asks again (`fuse`).
fn respond(kept: Bytes) -> Response {
    let length = HeaderValue::from(kept.len());
    let pieces = stream::unfold(kept, |mut rest| async move {
        let size = rest.len().min(UNIT);
        let piece = (size > 0).then(|| rest.split_to(size))?;
        Some((Ok::<_, Infallible>(piece), rest))
    });
    let pieces = pieces.fuse();
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        ),
        (header::CONTENT_LENGTH, length),
    ];
    (headers, Body::from_stream(pieces)).into_response()
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv6Addr};

    use axum::body::to_bytes;

    use super::*;
    use crate::http::Taking;

    fn network(last: u8) -> Network {
        Network::nearest(Some([192, 0, 2, last].into()))
    }

    /// The /64 with this number in the /56 with that one, all in one /48.
    fn inside(large: u16, small: u16) -> Network {
        let ip = Ipv6Addr::new(0x2001, 0xdb8, 1, large << 8 | small, 0, 0, 0, 1);
        Network::nearest(Some(IpAddr::V6(ip)))
    }

    fn unread() -> Unread {
        Unread::with(Memory::from_mib(256))
    }

    /// As many answers of so many bytes as somebody gets who reads none.
    fn hoard(
        unread: &Unread,
        networks: impl Iterator<Item = Network>,
        bytes: usize,
    ) -> Vec<Response> {
        let text = "a".repeat(bytes);
        let haste = Haste::default();
        let mut kept = Vec::new();
        for network in networks {
            while let Ok(answer) = unread.answer((network, &haste), &text) {
                kept.push(answer);
            }
        }
        kept
    }

    #[tokio::test]
    async fn an_answer_has_its_room_until_it_is_taken() {
        let (unread, haste) = (unread(), Haste::default());
        let text = "a".repeat(MIB - KIB);
        let mut kept = hoard(&unread, [network(1)].into_iter(), text.len());
        assert_eq!(kept.len(), 1, "1 MiB is for one address");
        assert!(unread.answer((network(2), &haste), &text).is_ok());

        let answer = kept.pop().unwrap();
        let length = (text.len() + 2).to_string();
        assert_eq!(answer.headers()[header::CONTENT_LENGTH], length);
        let taken = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(serde_json::from_slice::<String>(&taken).unwrap(), text);
        assert!(unread.answer((network(1), &haste), &text).is_ok());
    }

    /// Somebody has a /48, or a /56 of one, and asks from every network in it.
    #[tokio::test]
    async fn one_customer_has_a_small_part_whatever_addresses_they_use() {
        for size in [100, 300 * KIB] {
            let unread = unread();
            let has = |unread: &Unread| (unread.units - unread.usual.available_permits()) * 100;
            let _household = hoard(&unread, (0..=255).map(|small| inside(1, small)), size);
            assert!(has(&unread) <= unread.units * 100 / 12, "{size}");
            let _neighbour = hoard(&unread, [inside(2, 0)].into_iter(), size);
            assert!(!_neighbour.is_empty(), "nothing for others in the /48");
            let _all = hoard(&unread, (0..=255).map(|large| inside(large, 1)), size);
            assert!(has(&unread) <= unread.units * 100 / 8, "{size}");
            assert!(!hoard(&unread, [network(1)].into_iter(), size).is_empty());
        }
    }

    #[tokio::test]
    async fn a_large_answer_counts_for_all_that_it_takes_and_keeps_out_only_others_like_it() {
        let (unread, haste) = (unread(), Haste::default());
        // All in one /48, and then one address after the other. There are 16 MiB.
        let household = hoard(&unread, (0..4).map(|large| inside(large, 0)), 7 * MIB);
        assert_eq!(household.len(), 1);
        let others = hoard(&unread, (0..9).map(network), 7 * MIB);
        assert_eq!(others.len(), 1, "more is here than there is room for");
        assert!(unread.answer((network(1), &haste), &"usual").is_ok());
        drop((household, others));

        // Larger than all of it, so nothing else like it is here meanwhile.
        let alone = hoard(&unread, (0..9).map(network), 17 * MIB);
        assert_eq!(alone.len(), 1);
        assert!(hoard(&unread, (0..9).map(network), 2 * MIB).is_empty());
        assert!(unread.answer((network(1), &haste), &"usual").is_ok());
        drop(alone);
        assert_eq!(unread.large.available_permits(), unread.units);
    }

    /// `docs/limits.md` tells whoever runs a server how much there is.
    #[test]
    fn the_room_is_as_it_is_written_down() {
        let written = include_str!("../../../../docs/limits.md");
        let mib = |units: usize| match units * 10 * UNIT / MIB {
            tenths if tenths % 10 == 0 => format!("{} MiB", tenths / 10),
            tenths => format!("{}.{} MiB", tenths / 10, tenths % 10),
        };
        for (memory, name) in [(256, "256 MiB"), (1024, "1 GiB"), (2048, "2 GiB and more")] {
            let Unread { units, shares, .. } = Unread::with(Memory::from_mib(memory));
            let [of_56, of_48] = shares.wider();
            let expected = [units, shares.nearest(), of_56, of_48].map(mib);
            let expected = [vec![name.to_owned()], expected.to_vec()].concat();
            let row = format!("| {name} ");
            let row = written.lines().find(|line| line.starts_with(&row));
            let cells = row.unwrap().trim_matches('|').split('|');
            let cells: Vec<&str> = cells.map(str::trim).collect();
            assert_eq!(cells, expected);
        }
        let larger = Unread::with(Memory::from_mib(1 << 20)).units;
        assert_eq!(mib(larger), "128 MiB", "more memory gives no more");
    }

    /// The bytes that hyper has taken from the body, and not written yet, are still there.
    #[tokio::test]
    async fn a_piece_keeps_the_room_of_the_whole_and_the_hurry() {
        use futures_util::StreamExt as _;

        let unread = unread();
        let mut taking = Taking::new(std::time::Duration::from_secs(60));
        let haste = taking.haste();
        let text = "a".repeat(MIB - KIB);
        let answer = unread.answer((network(1), &haste), &text).unwrap();
        let mut pieces = answer.into_body().into_data_stream();
        let piece = pieces.next().await.unwrap().unwrap();
        drop(pieces);
        assert!(unread.answer((network(1), &haste), &"small").is_err());
        assert!(!taking.is_fast_enough(std::time::Duration::from_secs(60), 100));
        drop(piece);
        assert_eq!(unread.usual.available_permits(), unread.units);
        assert!(taking.is_fast_enough(std::time::Duration::from_secs(60), 100));
    }

    /// Whoever reads an answer may ask once more after its end, as a compression does.
    #[tokio::test]
    async fn the_end_of_an_answer_is_said_again_to_whoever_asks_again() {
        use futures_util::StreamExt as _;

        let answer = unread().answer((network(1), &Haste::default()), &"a".repeat(3 * UNIT));
        let mut pieces = answer.unwrap().into_body().into_data_stream();
        let mut taken = 0;
        while let Some(piece) = pieces.next().await {
            taken += piece.unwrap().len();
        }
        assert!(taken > 3 * UNIT, "{taken}");
        assert!(pieces.next().await.is_none());
    }

    /// A browser asks for a compressed answer. What compresses asks for one more piece after the last one.
    #[tokio::test]
    async fn an_answer_that_is_compressed_on_its_way_arrives_whole() {
        use axum::Router;
        use axum::extract::Request;
        use axum::routing::get;
        use tower::ServiceExt as _;

        // More than one piece.
        let size = 3 * UNIT;
        let unread = unread();
        let page = move || async move {
            let text = "a".repeat(size);
            unread
                .answer((network(1), &Haste::default()), &text)
                .unwrap()
        };
        let app = Router::new()
            .route("/", get(page))
            .layer(crate::compression::layer());
        for coding in ["gzip", "br"] {
            let request = Request::get("/").header(header::ACCEPT_ENCODING, coding);
            let sent = app.clone().oneshot(request.body(Body::empty()).unwrap());
            let sent = sent.await.unwrap();
            assert_eq!(sent.headers()[header::CONTENT_ENCODING], coding);
            let taken = to_bytes(sent.into_body(), usize::MAX).await.unwrap();
            assert!(
                !taken.is_empty() && taken.len() < size,
                "{coding}: {}",
                taken.len()
            );
        }
    }
}
