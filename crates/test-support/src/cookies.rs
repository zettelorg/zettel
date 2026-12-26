//! What a browser remembers between two requests.

use std::collections::BTreeMap;

use anyhow::Context as _;

/// Keeps cookies the way a browser does, as far as tests need it: by name, until they are taken back.
#[derive(Debug, Clone, Default)]
pub struct Cookies {
    /// By name.
    pub kept: BTreeMap<String, String>,
}

impl Cookies {
    /// With the cookies of a `Cookie` header in it.
    #[must_use]
    pub fn from_header(header: &str) -> Self {
        let pairs = header.split("; ").filter_map(|pair| pair.split_once('='));
        Self {
            kept: pairs.map(owned).collect(),
        }
    }

    /// Does what a `Set-Cookie` header says.
    ///
    /// # Errors
    ///
    /// Fails if it is not one that this server writes.
    pub fn keep(&mut self, set_cookie: &str) -> anyhow::Result<()> {
        let (pair, attributes) = set_cookie.split_once(';').context("no attributes")?;
        let (name, value) = owned(pair.split_once('=').context("no value")?);
        if attributes.contains("Max-Age=0;") {
            self.kept.remove(&name);
        } else {
            self.kept.insert(name, value);
        }
        Ok(())
    }

    /// The `Cookie` header, or `None` without any.
    #[must_use]
    pub fn header(&self) -> Option<String> {
        let pairs: Vec<String> = self
            .kept
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }
}

fn owned((name, value): (&str, &str)) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_is_kept_until_it_is_taken_back() {
        let mut cookies = Cookies::from_header("a=1; b=2=3");
        assert_eq!(cookies.kept["b"], "2=3");
        cookies.keep("a=4; Path=/; HttpOnly").unwrap();
        cookies.keep("b=; Max-Age=0; Path=/").unwrap();
        assert_eq!(cookies.header().as_deref(), Some("a=4"));
        assert!(cookies.keep("nonsense").is_err());
        cookies.kept.clear();
        assert_eq!(cookies.header(), None);
    }
}
