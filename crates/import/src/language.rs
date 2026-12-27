//! Code languages.

use std::fmt;

/// The language of a code block, as a short lowercase name such as `python`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CodeLanguage(String);

/// Where the short name is not simply the MIME type without its prefix. MIME types are spelled
/// the way Trilium writes them into class names: every special character becomes `-`.
const RENAMED: [(&str, &str); 30] = [
    ("application-javascript", "javascript"),
    ("application-javascript-env-backend", "javascript"),
    ("application-javascript-env-frontend", "javascript"),
    ("application-x-httpd-php", "php"),
    ("application-x-javascript", "javascript"),
    ("text-x-cython", "python"),
    ("text-x-c--src", "cpp"),
    ("text-x-cpp", "cpp"),
    ("text-x-csrc", "c"),
    ("text-x-dockerfile", "dockerfile"),
    ("text-x-fsharp", "fsharp"),
    ("text-x-gfm", "markdown"),
    ("text-x-httpd-php", "php"),
    ("text-x-mariadb", "sql"),
    ("text-x-mssql", "sql"),
    ("text-x-mysql", "sql"),
    ("text-x-nginx-conf", "nginx"),
    ("text-x-objectivec", "objectivec"),
    ("text-x-pgsql", "sql"),
    ("text-x-plsql", "sql"),
    ("text-x-rsrc", "r"),
    ("text-x-rustsrc", "rust"),
    ("text-x-sass", "scss"),
    ("text-x-sh", "bash"),
    ("text-x-shell", "bash"),
    ("text-x-sqlite", "sql"),
    ("text-x-sqlite-schema-trilium", "sql"),
    ("text-x-stex", "latex"),
    ("text-x-ttcn-asn", "asn1"),
    ("text-typescript-jsx", "tsx"),
];

/// Values that say "no particular language", the last being Trilium's automatic detection.
const PLAIN: [&str; 4] = ["", "plain", "plaintext", "trilium-auto"];

impl CodeLanguage {
    /// The language for a MIME type such as `text/x-python`. `None` for plain text.
    #[must_use]
    pub fn from_mime(mime: &str) -> Option<Self> {
        let name: String = mime
            .trim()
            .chars()
            .map(|c| match c.is_ascii_alphanumeric() {
                true => c.to_ascii_lowercase(),
                false => '-',
            })
            .take(64)
            .collect();
        if let Some((_, short)) = RENAMED.iter().find(|(long, _)| *long == name) {
            return Some(Self((*short).to_owned()));
        }
        let short = strip_prefixes(&name);
        (!PLAIN.contains(&short)).then(|| Self(short.to_owned()))
    }

    /// The language named by an element's classes, as in `language-text-x-python`.
    pub(crate) fn from_class(classes: &str) -> Option<Self> {
        classes
            .split_ascii_whitespace()
            .find_map(|class| class.strip_prefix("language-"))
            .and_then(Self::from_mime)
    }

    /// The short name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CodeLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn strip_prefixes(name: &str) -> &str {
    let name = name
        .strip_prefix("text-")
        .or_else(|| name.strip_prefix("application-"))
        .unwrap_or(name);
    name.strip_prefix("x-").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_types_and_classes() {
        let mime = |mime: &str| CodeLanguage::from_mime(mime).map(|l| l.as_str().to_owned());
        assert_eq!(mime("text/x-python").as_deref(), Some("python"));
        assert_eq!(mime("application/json").as_deref(), Some("json"));
        assert_eq!(mime("text/x-c++src").as_deref(), Some("cpp"));
        assert_eq!(
            mime("application/javascript;env=backend").as_deref(),
            Some("javascript")
        );
        assert_eq!(mime("text/x-brand-new").as_deref(), Some("brand-new"));
        assert_eq!(mime("text/plain"), None);
        assert_eq!(mime(""), None);

        let class = |class: &str| CodeLanguage::from_class(class).map(|l| l.as_str().to_owned());
        assert_eq!(
            class("hljs language-text-x-rustsrc").as_deref(),
            Some("rust")
        );
        assert_eq!(class("language-text-x-trilium-auto"), None);
        assert_eq!(class("hljs"), None);
    }
}
