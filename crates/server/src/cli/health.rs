//! `zettel health`: asks the server on this machine whether it answers. The container image has no shell and no
//! other program that could.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use zettel_server::Config;

/// Less than the 5 s that `compose.yaml` gives it.
const LIMIT: Duration = Duration::from_secs(4);

const REQUEST: &[u8] = b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";

/// How the answer begins if all is well. It is so while Postgres is away as well: starting the server again would
/// not bring that back, and would close every page.
const WELL: &[u8] = b"HTTP/1.1 200 ";

pub(crate) async fn run() -> Result<()> {
    check(reachable(Config::from_env()?.bind)).await
}

async fn check(address: SocketAddr) -> Result<()> {
    let asked = tokio::time::timeout(LIMIT, ask(address)).await;
    let answer = asked.with_context(|| format!("no answer from {address} in time"))?;
    let answer = answer.with_context(|| format!("asking {address}"))?;
    ensure!(answer == WELL, "the server at {address} is not well");
    Ok(())
}

async fn ask(address: SocketAddr) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(address).await?;
    stream.write_all(REQUEST).await?;
    let mut answer = Vec::new();
    stream
        .take(WELL.len() as u64)
        .read_to_end(&mut answer)
        .await?;
    Ok(answer)
}

/// A server that listens everywhere is asked by way of the machine itself.
fn reachable(bind: SocketAddr) -> SocketAddr {
    let ip = match bind.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip @ (IpAddr::V4(_) | IpAddr::V6(_)) => ip,
    };
    SocketAddr::new(ip, bind.port())
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn only_a_good_answer_is_one() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        for (answer, is_well) in [
            ("HTTP/1.1 200 OK\r\n\r\n{}", true),
            ("HTTP/1.1 500 Internal Server Error\r\n\r\n", false),
            ("", false),
        ] {
            let server = async {
                let (mut stream, _) = listener.accept().await?;
                let mut request = vec![0; REQUEST.len()];
                stream.read_exact(&mut request).await?;
                assert_eq!(request, REQUEST);
                stream.write_all(answer.as_bytes()).await
            };
            let (checked, served) = tokio::join!(check(address), server);
            served?;
            assert_eq!(checked.is_ok(), is_well, "{answer:?}: {checked:?}");
        }
        drop(listener);
        assert!(check(address).await.is_err());
        Ok(())
    }

    #[test]
    fn a_server_that_listens_everywhere_is_asked_on_this_machine() {
        for (bind, asked) in [
            ("0.0.0.0:8080", "127.0.0.1:8080"),
            ("[::]:80", "[::1]:80"),
            ("192.168.1.5:3000", "192.168.1.5:3000"),
        ] {
            assert_eq!(reachable(bind.parse().unwrap()).to_string(), asked);
        }
    }
}
