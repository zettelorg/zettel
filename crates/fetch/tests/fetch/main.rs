//! What the fetcher asks for, whom, and when it gives up. The internet is that of `zettel-fetch-mock`, so each test
//! sees every name that was looked up and every address that was connected to.

#[cfg(test)]
mod files;
#[cfg(test)]
mod limits;
#[cfg(test)]
mod local;
#[cfg(test)]
mod redirects;
#[cfg(test)]
mod refused;
#[cfg(test)]
mod sent;
#[cfg(test)]
mod support;
#[cfg(test)]
mod timing;
