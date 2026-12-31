//! The settings about what this server fetches from other sites: previews of links, and files for pages.

use anyhow::bail;
use zettel_fetch::{Allowed, Fetcher, Rules, Schemes, ranges};

/// Whether this server fetches what links lead to and files that somebody names, and from where.
#[derive(Debug, Clone)]
pub enum LinkPreviews {
    On(Rules),
    /// Nobody can ask for one, and nobody is shown one that is stored. Those are kept.
    Off,
}

impl LinkPreviews {
    /// What fetches them. Where they are off, there is nothing that could.
    pub(crate) fn fetcher(&self) -> Option<Fetcher> {
        match self {
            Self::On(rules) => Some(Fetcher::new(rules.clone())),
            Self::Off => None,
        }
    }
}

impl Default for LinkPreviews {
    fn default() -> Self {
        Self::On(Rules::default())
    }
}

/// Reads `ZETTEL_LINK_PREVIEWS…` through `var`.
pub(crate) fn read(
    var: impl Fn(&str) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<LinkPreviews> {
    // All three, whatever the first one says, so that a mistake does not wait until somebody turns it on.
    let allowed = var("ZETTEL_LINK_PREVIEWS_ALLOW")?.unwrap_or_default();
    let allowed: Allowed = match allowed.parse() {
        Ok(allowed) => allowed,
        Err(bad) => bail!("ZETTEL_LINK_PREVIEWS_ALLOW: {bad}"),
    };
    let refused = match ranges(&var("ZETTEL_LINK_PREVIEWS_REFUSE")?.unwrap_or_default()) {
        Ok(refused) => refused,
        Err(bad) => bail!("ZETTEL_LINK_PREVIEWS_REFUSE: {bad}"),
    };
    let on = |schemes| LinkPreviews::On(Rules::new(schemes, allowed, refused));
    let word = var("ZETTEL_LINK_PREVIEWS")?;
    Ok(match word.as_deref().map(str::trim) {
        None | Some("on" | "true") => on(Schemes::OnlyHttps),
        Some("with-http") => on(Schemes::HttpToo),
        Some("off" | "false") => LinkPreviews::Off,
        Some(other) => {
            bail!("ZETTEL_LINK_PREVIEWS={other:?} must be on, off or with-http")
        }
    })
}

/// Says at the start what people who write here can have the server fetch, if it is more than what is public.
pub(crate) fn tell(previews: &LinkPreviews) {
    match previews {
        LinkPreviews::On(rules) if !rules.allowed().is_empty() => tracing::warn!(
            "ZETTEL_LINK_PREVIEWS_ALLOW is set: whoever can write on a page of this server can have it fetch addresses in \
             its own network, and read what answers there: as a preview of a link, or whole as a file"
        ),
        LinkPreviews::On(_) | LinkPreviews::Off => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_with(vars: &[(&str, &str)]) -> anyhow::Result<LinkPreviews> {
        read(|name| {
            let found = vars.iter().find(|(known, _)| *known == name);
            Ok(found.map(|(_, value)| (*value).to_owned()))
        })
    }

    #[test]
    fn a_server_fetches_what_is_public_unless_somebody_says_otherwise() {
        for (word, expected) in [
            (None, Some(Schemes::OnlyHttps)),
            (Some("on"), Some(Schemes::OnlyHttps)),
            (Some("true"), Some(Schemes::OnlyHttps)),
            (Some("with-http"), Some(Schemes::HttpToo)),
            (Some("off"), None),
            (Some("false"), None),
        ] {
            let vars = word.map(|word| ("ZETTEL_LINK_PREVIEWS", word));
            let found = match read_with(vars.as_slice()).unwrap() {
                LinkPreviews::On(rules) => {
                    assert!(rules.allowed().is_empty() && rules.refused().is_empty());
                    Some(rules.schemes())
                }
                LinkPreviews::Off => None,
            };
            assert_eq!(found, expected, "{word:?}");
        }
    }

    #[test]
    fn a_mistake_is_told_also_while_it_is_off() {
        for (name, value) in [
            ("ZETTEL_LINK_PREVIEWS", "http"),
            ("ZETTEL_LINK_PREVIEWS_ALLOW", "192.168.0.0/99"),
            ("ZETTEL_LINK_PREVIEWS_REFUSE", "nas.lan"),
        ] {
            let vars = [(name, value), ("ZETTEL_LINK_PREVIEWS", "off")];
            let error = read_with(&vars).unwrap_err();
            assert!(format!("{error:#}").contains(name), "{error:#}");
        }
    }
}
