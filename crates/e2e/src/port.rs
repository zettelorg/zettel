//! Addresses to listen at.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicU16, Ordering};

use anyhow::{Context as _, Result};

/// The system hands out ports from 32768 on by itself, to whoever connects somewhere or does not care where
/// it listens. One below stays free while its server is down, so a server that is started again
/// has the address that its clients know.
const FIRST: u16 = 20_000;
const COUNT: u16 = 10_000;

/// An address on this machine where nobody listens. Each call returns another one.
///
/// # Errors
///
/// Fails if there is none.
pub fn free_address() -> Result<SocketAddr> {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    // Every test is a process of its own, and those that run at the same time begin far apart.
    let begin = u16::try_from(std::process::id().wrapping_mul(37) % u32::from(COUNT))?;
    for _ in 0..COUNT {
        let step = NEXT.fetch_add(1, Ordering::Relaxed);
        let port = FIRST + begin.wrapping_add(step) % COUNT;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        if TcpListener::bind(address).is_ok() {
            return Ok(address);
        }
    }
    None.context("every port is taken")
}
