//! Which address a request came from.

use std::net::{IpAddr, SocketAddr};
use std::sync::Once;

use axum::extract::ConnectInfo;
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use ipnet::IpNet;
use zettel_db::ClientInfo;

const FORWARDED_FOR: &str = "x-forwarded-for";

/// Where `parts` came from. Without an address when the request did not arrive over a socket, as in
/// tests that call the router directly.
pub(crate) fn client_info<'a>(parts: &'a Parts, trusted: &[IpNet]) -> ClientInfo<'a> {
    let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>();
    ClientInfo {
        ip: peer.map(|ConnectInfo(peer)| client_ip(peer.ip(), &parts.headers, trusted)),
        user_agent: parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|agent| agent.to_str().ok()),
    }
}

/// Whether `ip` belongs to a proxy in one of the ranges.
pub(super) fn is_trusted(ip: IpAddr, trusted: &[IpNet]) -> bool {
    trusted.iter().any(|range| range.contains(&ip))
}

/// The address of the client that the outermost trusted proxy saw.
///
/// Each proxy appends the address it was called from to `X-Forwarded-For`, so the list is only as
/// true as whoever wrote each entry. It is therefore read from the end: entries count while they
/// were written by a trusted proxy, and the first address that is not one is the client.
fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> IpAddr {
    let is_trusted = |ip: IpAddr| is_trusted(ip, trusted);
    let mut client = peer.to_canonical();
    if !is_trusted(client) {
        if headers.contains_key(FORWARDED_FOR) {
            warn_once(client);
        }
        return client;
    }
    // Several lines mean the same as one line with their values joined in order.
    let entries: Vec<Option<IpAddr>> = headers
        .get_all(FORWARDED_FOR)
        .iter()
        .flat_map(|line| line.to_str().unwrap_or_default().split(','))
        .map(|entry| entry.trim().parse().ok())
        .collect();
    for entry in entries.into_iter().rev() {
        // An entry nobody can read hides who wrote the ones before it.
        let Some(ip) = entry else { break };
        client = ip.to_canonical();
        if !is_trusted(client) {
            break;
        }
    }
    client
}

/// Behind a proxy that is not listed, everyone seems to have its address, and shares its limits.
fn warn_once(peer: IpAddr) {
    static WARNED: Once = Once::new();
    WARNED.call_once(|| {
        tracing::warn!(
            %peer,
            "ignoring X-Forwarded-For from an address that is not in ZETTEL_TRUSTED_PROXIES"
        );
    });
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const CLIENT: &str = "203.0.113.7";

    fn seen(peer: &str, lines: &[&[u8]]) -> String {
        let trusted = ["10.0.0.0/8", "fd00::/8"].map(|range| range.parse().unwrap());
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append(FORWARDED_FOR, HeaderValue::from_bytes(line).unwrap());
        }
        client_ip(peer.parse().unwrap(), &headers, &trusted).to_string()
    }

    #[test]
    fn a_stranger_cannot_choose_its_address() {
        assert_eq!(seen(CLIENT, &[]), CLIENT);
        assert_eq!(seen(CLIENT, &[b"198.51.100.1"]), CLIENT);
        assert_eq!(seen(CLIENT, &[b"10.0.0.1"]), CLIENT);
    }

    #[test]
    fn trusted_proxies_are_skipped_from_the_end() {
        assert_eq!(seen("10.0.0.1", &[]), "10.0.0.1");
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7"]), CLIENT);
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7, 10.0.0.2"]), CLIENT);
        assert_eq!(seen("fd00::1", &[b"203.0.113.7,10.0.0.2"]), CLIENT);
        // The client sent the first entry itself.
        assert_eq!(seen("10.0.0.1", &[b"198.51.100.1, 203.0.113.7"]), CLIENT);
        assert_eq!(seen("10.0.0.1", &[b"10.0.0.3, 10.0.0.2"]), "10.0.0.3");
    }

    #[test]
    fn several_header_lines_are_one_list() {
        assert_eq!(seen("10.0.0.1", &[b"198.51.100.1", b"203.0.113.7"]), CLIENT);
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7", b"10.0.0.2"]), CLIENT);
    }

    #[test]
    fn an_entry_that_is_no_address_ends_the_walk() {
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7, unknown"]), "10.0.0.1");
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7, x, 10.0.0.2"]), "10.0.0.2");
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7, "]), "10.0.0.1");
        assert_eq!(seen("10.0.0.1", &[b"203.0.113.7", b"\xff"]), "10.0.0.1");
    }

    #[test]
    fn an_ipv4_address_inside_ipv6_is_the_ipv4_address() {
        assert_eq!(seen("::ffff:203.0.113.7", &[]), CLIENT);
        assert_eq!(seen("::ffff:10.0.0.1", &[b"::ffff:203.0.113.7"]), CLIENT);
        let mapped = b"203.0.113.7, ::ffff:10.0.0.2";
        assert_eq!(seen("::ffff:10.0.0.1", &[mapped]), CLIENT);
    }
}
