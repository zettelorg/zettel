//! Formatting written as classes and inline CSS.

use super::Converter;
use super::dom::NodeId;
use super::line::Style;
use crate::document::{Color, Mark};
use crate::text::shorten;
use crate::warning::Warning;

/// What splitting off a declaration is charged as, on top of its length.
const UNITS_PER_DECLARATION: usize = 10;

/// What reading a colour is charged as, on top of its length.
const UNITS_PER_COLOR: usize = 50;

impl Converter<'_> {
    /// The formatting inside a `span` or `font` element.
    pub(super) fn styled(&mut self, id: NodeId, outer: &Style) -> Style {
        let mut style = outer.clone();
        let dom = self.dom;
        if dom.has_class(id, "math-tex") {
            style.marks.add(Mark::Code);
            self.warn(Warning::FormulaAsText);
        }
        if dom.has_class(id, "tn-icon") {
            self.formatting_lost("icon");
        }
        if dom.has_any_class(id, &["text-tiny", "text-small", "text-big", "text-huge"]) {
            self.formatting_lost("font-size");
        }
        if let Some(color) = dom.uncharged_attribute(id, "color") {
            self.color(color, Mark::Color, &mut style);
        }
        for (property, value) in declarations(dom.style(id)) {
            dom.work.charge(UNITS_PER_DECLARATION);
            self.declaration(&property, value, &mut style);
        }
        style
    }

    /// Reports the layout of a paragraph or heading, none of which is kept.
    pub(super) fn block_layout(&mut self, id: NodeId) {
        let dom = self.dom;
        for (property, _) in declarations(dom.style(id)) {
            dom.work.charge(UNITS_PER_DECLARATION);
            if matches!(property.as_str(), "margin-left" | "text-align") {
                self.formatting_lost(&property);
            }
        }
    }

    pub(super) fn formatting_lost(&mut self, formatting: &str) {
        self.warn(Warning::FormattingLost {
            formatting: shorten(formatting),
        });
    }

    fn declaration(&mut self, property: &str, value: &str, style: &mut Style) {
        match property {
            "color" => self.color(value, Mark::Color, style),
            "background-color" | "background" => self.color(value, Mark::Background, style),
            "font-weight" if is_bold(value) => style.marks.add(Mark::Bold),
            "font-style" if value.eq_ignore_ascii_case("italic") => style.marks.add(Mark::Italic),
            "text-decoration" | "text-decoration-line" => {
                let value = value.to_ascii_lowercase();
                if value.contains("underline") {
                    style.marks.add(Mark::Underline);
                }
                if value.contains("line-through") {
                    style.marks.add(Mark::Strike);
                }
            }
            "font-size" | "font-family" => self.formatting_lost(property),
            _ => {}
        }
    }

    fn color(&mut self, css: &str, mark: fn(Color) -> Mark, style: &mut Style) {
        self.dom.work.charge(UNITS_PER_COLOR);
        match Color::from_css(css) {
            Some(color) => style.marks.add(mark(color)),
            None => self.formatting_lost(&format!("color: {}", shorten(css))),
        }
    }
}

fn is_bold(weight: &str) -> bool {
    weight.to_ascii_lowercase().starts_with("bold")
        || weight.parse::<u16>().is_ok_and(|weight| weight >= 600)
}

/// The declarations of a `style` attribute, with lowercase property names.
pub(super) fn declarations(css: &str) -> impl Iterator<Item = (String, &str)> {
    css.split(';').filter_map(|declaration| {
        let (property, value) = declaration.split_once(':')?;
        let value = value.trim().trim_end_matches("!important").trim_end();
        Some((property.trim().to_ascii_lowercase(), value))
    })
}
