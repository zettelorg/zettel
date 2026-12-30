//! A web site on this machine, for the previews of links to it.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Result;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

/// A web server on a free port of 127.0.0.1. Every page of it has the title [`Site::TITLE`] and the picture
/// [`Site::PICTURE`]. It ends when this is dropped.
#[derive(Debug)]
pub struct Site {
    address: SocketAddr,
    asked: Arc<AtomicU32>,
    _server: JoinSet<()>,
}

impl Site {
    /// What its pages are called.
    pub const TITLE: &'static str = "At home";
    /// The bytes of its picture.
    pub const PICTURE: &'static [u8] = b"\x89PNG\r\n\x1a\n0123456789";

    /// # Errors
    ///
    /// Fails without a free port.
    pub async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let asked = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&asked);
        let mut server = JoinSet::new();
        server.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                // Whoever asks may be killed meanwhile.
                let _ = answer(stream).await;
            }
        });
        Ok(Self {
            address,
            asked,
            _server: server,
        })
    }

    /// Where it listens: what `ZETTEL_LINK_PREVIEWS_ALLOW` has to name.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The address of one of its pages.
    #[must_use]
    pub fn link(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    /// How many connections it has had.
    #[must_use]
    pub fn asked(&self) -> u32 {
        self.asked.load(Ordering::Relaxed)
    }
}

async fn answer(mut stream: TcpStream) -> Result<()> {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        if stream.read_buf(&mut request).await? == 0 {
            return Ok(());
        }
    }
    let page = format!(
        "<head><title>{}</title><meta property=og:image content=/picture></head>",
        Site::TITLE
    );
    let body = if request.starts_with(b"GET /picture ") {
        Site::PICTURE
    } else {
        page.as_bytes()
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(&[head.as_bytes(), body].concat()).await?;
    Ok(stream.shutdown().await?)
}
