//! Rooms, the saver and the work in the background, without a real database behind them: `store.rs` fails
//! whenever a test wants it to. Time stands still unless everybody waits for it, so an hour passes in no
//! time. Only the tests in `sockets/` go over TCP, against the whole application, and take real time.

mod limits;
mod memory;
mod page;
mod rig;
mod rooms;
mod saving;
mod settling;
mod shares;
mod sockets;
mod store;
