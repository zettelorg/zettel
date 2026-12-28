//! HTML that is safe to open.
//!
//! [`Html`] can only be made of tags that are written in this crate, and of text and values that it escapes
//! itself. So nothing that somebody typed into a page is ever HTML here, whatever it looks like. Every document
//! also forbids scripts, frames and forms for itself, should a browser read something another way.

/// What a document may do: show itself, and pictures and sound from its own folder. No script, no frame, no form,
/// and nothing from the web.
const POLICY: &str = "default-src 'none'; img-src 'self' file: data:; media-src 'self' file:; \
                      style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";

/// How the pages look, in light and in dark.
const STYLE: &str = include_str!("page.css");

/// HTML that is made of the tags of this crate alone, and of text and values that it has escaped itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Html(String);

impl Html {
    /// Nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The beginning of a document with this title, up to where its body begins.
    #[must_use]
    pub fn document(title: &str) -> Self {
        let mut html = Self(String::from("<!doctype html>\n"));
        html.open("html", &[]).open("head", &[]);
        html.void("meta", &[("charset", "utf-8")]);
        html.void(
            "meta",
            &[
                ("http-equiv", "Content-Security-Policy"),
                ("content", POLICY),
            ],
        );
        let viewport = "width=device-width, initial-scale=1";
        html.void("meta", &[("name", "viewport"), ("content", viewport)]);
        html.void("meta", &[("name", "generator"), ("content", "Zettel")]);
        html.open("title", &[]).text(title).close("title");
        html.open("style", &[]);
        // Our own, and it has no `<`.
        html.0.push_str(STYLE);
        html.close("style").close("head");
        html.0.push('\n');
        html.open("body", &[]);
        html
    }

    /// The end of a document.
    pub fn end(&mut self) -> &mut Self {
        self.close("body").close("html");
        self.0.push('\n');
        self
    }

    /// `<tag name="value">`. The values are escaped.
    pub fn open(&mut self, tag: &'static str, attributes: &[(&'static str, &str)]) -> &mut Self {
        self.0.push('<');
        self.0.push_str(tag);
        for (name, value) in attributes {
            self.0.push(' ');
            self.0.push_str(name);
            self.0.push_str("=\"");
            escape(value, &mut self.0);
            self.0.push('"');
        }
        self.0.push('>');
        self
    }

    /// A tag that has no end, such as `<hr>`.
    pub fn void(&mut self, tag: &'static str, attributes: &[(&'static str, &str)]) -> &mut Self {
        self.open(tag, attributes)
    }

    /// `</tag>`
    pub fn close(&mut self, tag: &'static str) -> &mut Self {
        self.0.push_str("</");
        self.0.push_str(tag);
        self.0.push('>');
        self
    }

    /// Text, escaped.
    pub fn text(&mut self, text: &str) -> &mut Self {
        escape(text, &mut self.0);
        self
    }

    /// A line break in the source, which shows nothing.
    pub fn line(&mut self) -> &mut Self {
        self.0.push('\n');
        self
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

/// The one place where text becomes HTML: in an element, or in a value between double quotes.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_values_are_never_html() {
        let hostile = "</title><script>alert(1)</script> \" ' & <img src=x onerror=alert(1)>";
        let mut html = Html::document(hostile);
        html.open("a", &[("href", hostile)])
            .text(hostile)
            .close("a");
        let written = html.end().as_str().to_owned();
        assert_eq!(written.matches("<script").count(), 0, "{written}");
        assert_eq!(written.matches("<img").count(), 0, "{written}");
        assert_eq!(written.matches("</title>").count(), 1, "{written}");
        let escaped = "&lt;/title&gt;&lt;script&gt;alert(1)&lt;/script&gt; &quot; &#39; &amp; \
                       &lt;img src=x onerror=alert(1)&gt;";
        assert_eq!(written.matches(escaped).count(), 3, "{written}");
        // A value cannot end itself, so it cannot begin another attribute.
        assert!(
            written.contains(&format!("<a href=\"{escaped}\">")),
            "{written}"
        );
    }

    #[test]
    fn a_document_forbids_what_it_does_not_need() {
        let html = Html::document("Trip");
        let written = html.as_str();
        assert!(written.starts_with("<!doctype html>\n<html><head><meta charset=\"utf-8\">"));
        assert!(written.contains("default-src &#39;none&#39;"), "{written}");
        assert!(written.contains("form-action &#39;none&#39;"), "{written}");
        assert!(!POLICY.contains("script-src"));
        assert!(!POLICY.contains("http"));
        // Or a title could end the styles.
        assert!(!STYLE.contains('<'));
    }
}
