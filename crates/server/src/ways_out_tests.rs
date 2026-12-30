//! A connection to an address that somebody else has chosen is made in one place: the network of `zettel-fetch`,
//! which takes a `Reachable` and nothing else. Rust cannot hold the other crates to it: whoever has tokio can
//! connect. So this reads the sources of everything that the server is made of, and has a list of each file that
//! names a way out. Adding a line is a decision that a review sees.

use std::collections::BTreeSet;

use super::sources;

/// What a file has to name to open a connection, to find an address, or to give the fetcher another network.
const WAYS_OUT: [&str; 12] = [
    "TcpStream::connect",
    "TcpSocket::new",
    "UdpSocket::",
    "UnixStream::connect",
    "lookup_host(",
    "to_socket_addrs",
    "reqwest::Client",
    "ClientBuilder::new",
    "connect_async",
    "connect_with(",
    "impl Network for",
    "with_network(",
];

#[test]
fn a_connection_is_opened_in_the_places_of_the_list() {
    let leads_out = |code: &str| {
        let lines = code.lines();
        let mut code = lines.filter(|line| !line.trim_start().starts_with("//"));
        code.any(|line| WAYS_OUT.iter().any(|way| line.contains(way)))
    };
    let sources = sources();
    let found = sources.iter().filter(|(_, code)| leads_out(code));
    let found: BTreeSet<&str> = found.map(|(name, _)| name.as_str()).collect();
    let listed = BTreeSet::from([
        // The place: `System::connect` goes to a `Reachable`, which only the rules of `zettel-reach` make.
        "fetch/src/network.rs",
        // `Fetcher::with_network` takes the network. Nobody but a test has another one than the system's.
        "fetch/src/fetcher.rs",
        // The database, which the admin names.
        "db/src/connect.rs",
        "db/src/body/lock.rs",
        "db/src/reach.rs",
        // The provider of single sign-on, which the admin names.
        "oidc/src/http.rs",
        // The provider of language models, which an admin of the server names. `network.rs` looks that name up and
        // shows every address to the door for providers of `zettel-reach`: its client is given what came back as
        // an `AtProvider`, and for a number nothing. It sends no request to another address than the one that the
        // door has read, and follows no answer that sends on.
        "ai/src/claude.rs",
        "ai/src/network.rs",
        // It listens, and connects to nobody.
        "server/src/serve.rs",
        // `zettel health` asks this server itself.
        "server/src/cli/health.rs",
    ]);
    assert_eq!(found, listed);
}

/// Whoever has the fetcher can have this server go to an address of somebody's choice, by the rules that hold for all. What
/// the asker then learns is for each of these to decide.
#[test]
fn an_address_of_somebody_is_fetched_in_the_places_of_the_list() {
    let sources = sources();
    let asks = |code: &str| {
        let lines = code.lines();
        let mut code = lines.filter(|line| !line.trim_start().starts_with("//"));
        code.any(|line| line.contains(".fetcher()"))
    };
    let found = sources.iter().filter(|(_, code)| asks(code));
    let found: BTreeSet<&str> = found.map(|(name, _)| name.as_str()).collect();
    let listed = BTreeSet::from([
        // Makes it, by the settings.
        "server/src/state.rs",
        // Only whether there is one: that is whether previews are on.
        "server/src/meta.rs",
        "server/src/previews/routes.rs",
        // A person at a browser asks, and learns only whether it worked.
        "server/src/previews/worker.rs",
        // A person or a program asks, and gets the file, or hears why not.
        "server/src/files/fetch.rs",
    ]);
    assert_eq!(found, listed);
}
