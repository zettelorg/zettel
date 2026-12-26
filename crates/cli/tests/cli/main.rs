//! The real `ztl`, run as a program against a server that answers whatever a test wants.

mod asking;
mod credentials;
#[cfg(test)]
mod mcp;
mod output;
#[cfg(test)]
mod requests;
#[cfg(test)]
mod support;
