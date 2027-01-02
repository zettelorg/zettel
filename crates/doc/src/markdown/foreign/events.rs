//! What the parser finds in a text from elsewhere, as the steps that make a page of it.

mod links;
mod web;

use std::collections::VecDeque;
use std::iter::Peekable;
use std::ops::Range;

use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, CowStr, Event, Tag, TagEnd};
use zettel_api::BlockContent;

use self::links::{Shown, named};
use super::super::formula::{MATH, without_code};
use super::super::inline::Piece;
use super::super::parse::Step;
use super::super::toggle;
use super::callout::{Fold, Head, Look, head};
use super::html::{is_known, only_pictures, without_comments};
use super::{Changed, Changes, Dialect, Surroundings};

type At = Range<usize>;

pub(super) struct Reader<'a, 's, I: Iterator<Item = (Event<'a>, At)>> {
    events: Peekable<I>,
    dialect: Dialect,
    around: &'s mut dyn Surroundings,
    changed: &'s mut Changes,
    ready: VecDeque<Step<'a>>,
    /// The end of a line, until it is certain that the line goes on.
    line_end: Option<Step<'a>>,
    /// Pictures that come after the heading or the table that is open.
    pictures: Vec<Shown>,
    /// How many headings and tables are open, in which there is a place for text only, and how many styles.
    fixed: usize,
    styles: usize,
    is_code: bool,
    /// At the beginning of an item of a list.
    at_item: bool,
    /// In the title of a callout, which ends with its line.
    in_title: bool,
    /// Right after a picture that has a block of its own.
    after_picture: bool,
    /// What the next words are a note to.
    footnote: Option<String>,
    /// Right after a formula in a line.
    after_formula: bool,
}

impl<'a, I: Iterator<Item = (Event<'a>, At)>> Iterator for Reader<'a, '_, I> {
    type Item = Step<'a>;

    fn next(&mut self) -> Option<Step<'a>> {
        loop {
            if let Some(step) = self.ready.pop_front() {
                return Some(self.apart(step));
            }
            let (event, at) = self.events.next()?;
            self.read(event, at);
        }
    }
}

const NOWHERE: At = 0..0;

fn text(text: impl Into<CowStr<'static>>) -> Step<'static> {
    Step::Piece(Piece::Text(text.into()))
}

impl<'a, 's, I: Iterator<Item = (Event<'a>, At)>> Reader<'a, 's, I> {
    pub(super) fn new(
        events: I,
        dialect: Dialect,
        (around, changed): (&'s mut dyn Surroundings, &'s mut Changes),
    ) -> Self {
        Self {
            events: events.peekable(),
            dialect,
            around,
            changed,
            ready: VecDeque::new(),
            line_end: None,
            pictures: Vec::new(),
            fixed: 0,
            styles: 0,
            is_code: false,
            at_item: false,
            in_title: false,
            after_picture: false,
            footnote: None,
            after_formula: false,
        }
    }

    /// The next step, or a space before it: two formulas directly beside each other would be one here, and that one is broken, as
    /// `\alpha` and `x` are no `\alphax`.
    fn apart(&mut self, step: Step<'a>) -> Step<'a> {
        let is_between = match &step {
            Step::Piece(
                Piece::Begin(_) | Piece::End(_) | Piece::OpenLink(_) | Piece::CloseLink,
            ) => true,
            Step::Event(Event::Start(tag), _) => is_inline(&tag.to_end()),
            Step::Event(Event::End(tag), _) => is_inline(tag),
            Step::Event(..) | Step::Piece(_) | Step::Host(_) => false,
        };
        if is_between {
            return step;
        }
        let is_formula = matches!(step, Step::Piece(Piece::Formula(_)));
        if is_formula && std::mem::take(&mut self.after_formula) {
            self.ready.push_front(step);
            return text(" ");
        }
        self.after_formula = is_formula;
        step
    }

    fn count(&mut self, what: Changed) {
        self.changed.count(what, 1);
    }

    /// Everything goes out here: a line that ended before a piece of text goes on with it.
    fn push(&mut self, step: Step<'a>) {
        let is_text = !matches!(
            &step,
            Step::Event(Event::Start(_) | Event::End(_), _) | Step::Host(_)
        );
        let is_inline = is_text
            || matches!(&step, Step::Event(Event::Start(tag), _) if is_inline(&tag.to_end()));
        let line_end = self.line_end.take();
        if is_inline {
            self.after_picture = false;
            self.ready.extend(line_end);
        }
        self.ready.push_back(step);
    }

    fn event(&mut self, event: Event<'a>) {
        self.push(Step::Event(event, NOWHERE));
    }

    fn read(&mut self, event: Event<'a>, at: At) {
        let at_item = std::mem::take(&mut self.at_item);
        match event {
            Event::Start(tag) => self.start(tag, at, at_item),
            Event::End(tag) => self.end(tag, at),
            Event::Text(words) if self.is_code => self.push(Step::Event(Event::Text(words), at)),
            Event::Text(words) => self.text(words, at_item),
            Event::InlineMath(formula) => {
                self.push(Step::Piece(Piece::Formula(without_code(formula))));
            }
            Event::DisplayMath(formula) => self.formula(formula),
            Event::InlineHtml(html) => self.inline_html(html),
            Event::FootnoteReference(name) => self.push(text(format!("[^{name}]"))),
            Event::SoftBreak | Event::HardBreak => self.line_ends(event),
            Event::Code(_) | Event::Html(_) | Event::Rule | Event::TaskListMarker(_) => {
                self.push(Step::Event(event, at));
            }
        }
    }

    fn start(&mut self, tag: Tag<'a>, at: At, at_item: bool) {
        match tag {
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            } => {
                let words = self.words();
                self.link((link_type, &dest_url, title), words);
            }
            Tag::Image {
                link_type,
                dest_url,
                ..
            } => {
                let words = self.words();
                let picture = named(link_type, &dest_url, words.plain);
                self.shown(&picture);
                words.pictures.iter().for_each(|inner| self.shown(inner));
            }
            Tag::BlockQuote(kind) => self.quote(kind),
            Tag::HtmlBlock => self.html_block(),
            Tag::FootnoteDefinition(name) => {
                self.count(Changed::FootnoteAsText);
                self.footnote = Some(format!("[^{name}]: "));
            }
            Tag::Paragraph => {
                self.at_item = at_item;
                self.push(Step::Event(Event::Start(tag), at));
                if let Some(name) = self.footnote.take() {
                    self.push(text(name));
                }
            }
            Tag::Item => {
                self.at_item = true;
                self.push(Step::Event(Event::Start(tag), at));
            }
            Tag::Heading { .. } | Tag::Table(_) => {
                self.fixed += 1;
                self.push(Step::Event(Event::Start(tag), at));
            }
            Tag::CodeBlock(_) => {
                self.is_code = true;
                self.push(Step::Event(Event::Start(tag), at));
            }
            Tag::Strong | Tag::Emphasis | Tag::Strikethrough => {
                self.styles += 1;
                self.push(Step::Event(Event::Start(tag), at));
            }
            Tag::List(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => self.push(Step::Event(Event::Start(tag), at)),
        }
    }

    fn end(&mut self, tag: TagEnd, at: At) {
        match tag {
            TagEnd::Paragraph | TagEnd::BlockQuote(_) => self.in_title = false,
            TagEnd::CodeBlock => self.is_code = false,
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough => {
                self.styles = self.styles.saturating_sub(1);
            }
            TagEnd::FootnoteDefinition => {
                if let Some(name) = self.footnote.take() {
                    self.event(Event::Start(Tag::Paragraph));
                    self.push(text(name));
                    self.event(Event::End(TagEnd::Paragraph));
                }
                return;
            }
            TagEnd::Heading(_) | TagEnd::Table => {
                self.fixed = self.fixed.saturating_sub(1);
                self.push(Step::Event(Event::End(tag), at));
                if self.fixed == 0 {
                    for picture in std::mem::take(&mut self.pictures) {
                        self.picture_block(picture);
                    }
                }
                return;
            }
            TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
            | TagEnd::MetadataBlock(_) => {}
        }
        self.push(Step::Event(Event::End(tag), at));
    }

    fn text(&mut self, words: CowStr<'a>, at_item: bool) {
        let words = match at_item.then(|| self.other_task(&words)).flatten() {
            Some(rest) => {
                self.count(Changed::TaskState);
                self.event(Event::TaskListMarker(false));
                rest.to_owned().into()
            }
            None => words,
        };
        // What stands behind a picture is a new line.
        let words = match self.after_picture {
            true => words.trim_start().to_owned().into(),
            false => words,
        };
        self.words_of_text(words);
    }

    /// The text of a task that is neither open nor done, such as `[/] half`.
    fn other_task<'t>(&self, words: &'t str) -> Option<&'t str> {
        let mut letters = words.strip_prefix('[')?.chars();
        let state = letters.next()?;
        let rest = letters.as_str().strip_prefix(']')?;
        let is_state = match self.dialect {
            Dialect::Markdown | Dialect::Notion => "-/~>".contains(state),
            Dialect::Obsidian => state != ']',
        };
        (is_state && (rest.is_empty() || rest.starts_with(' '))).then(|| rest.trim_start())
    }

    fn line_ends(&mut self, event: Event<'a>) {
        if self.after_picture {
            return;
        }
        if self.in_title && self.styles == 0 {
            self.in_title = false;
            self.event(Event::End(TagEnd::Paragraph));
            self.event(Event::Start(Tag::Paragraph));
            return;
        }
        let event = match (self.dialect, event) {
            (Dialect::Obsidian | Dialect::Notion, Event::SoftBreak) => Event::HardBreak,
            (Dialect::Markdown | Dialect::Obsidian | Dialect::Notion, event) => event,
        };
        self.line_end = Some(Step::Event(event, NOWHERE));
    }

    /// A formula between `$$` is a block, but where there can be none.
    fn formula(&mut self, formula: CowStr<'a>) {
        if self.fixed + self.styles > 0 {
            self.push(Step::Piece(Piece::Formula(formula)));
            return;
        }
        let source = format!("{}\n", formula.trim_matches('\n'));
        self.event(Event::End(TagEnd::Paragraph));
        self.event(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(
            MATH.into(),
        ))));
        self.event(Event::Text(source.into()));
        self.event(Event::End(TagEnd::CodeBlock));
        self.event(Event::Start(Tag::Paragraph));
        self.after_picture = true;
    }

    /// The next event, if it is a line of text that begins.
    fn paragraph(&mut self) -> bool {
        let begins = |(event, _): &(Event<'_>, At)| matches!(event, Event::Start(Tag::Paragraph));
        self.events.next_if(begins).is_some()
    }

    /// The first text of a quote, as far as it is one, and whether the quote begins with a line of text.
    fn first_words(&mut self) -> (CowStr<'a>, bool) {
        let has_text = self.paragraph();
        let words = match self.events.peek() {
            Some((Event::Text(words), _)) if has_text => words.clone(),
            Some(_) | None => "".into(),
        };
        (words, has_text)
    }

    fn quote(&mut self, kind: Option<BlockQuoteKind>) {
        if let Some(kind) = kind {
            self.push(Step::Host(of_github(kind).callout()));
            return;
        }
        let (first, has_text) = self.first_words();
        if let Some(head) = head(&first) {
            self.events.next();
            self.callout(&head);
            return;
        }
        self.event(Event::Start(Tag::BlockQuote(None)));
        if has_text {
            self.event(Event::Start(Tag::Paragraph));
        }
    }

    fn callout(&mut self, head: &Head<'_>) {
        let look = Look::of(head.kind);
        // Bold words are no part of the text that was looked at.
        let next = self.events.peek().map(|(event, _)| event);
        let goes_on = !matches!(next, Some(Event::SoftBreak | Event::End(_)) | None);
        let title = head.whole_title(look.is_some(), goes_on);
        let look = look.unwrap_or_else(|| {
            self.changed.count(Changed::UnknownCallout, 1);
            Look::NOTE
        });
        match head.fold {
            Fold::Closed => {
                self.count(Changed::FoldedCallout);
                self.push(Step::Host(BlockContent::Toggle { text: Vec::new() }));
                self.push(text(format!("{} ", look.icon)));
            }
            Fold::None => self.push(Step::Host(look.callout())),
        }
        self.in_title = goes_on || !title.is_empty();
        if self.in_title {
            self.words_of_text(title.into());
        } else {
            // Its first line is that of the callout.
            self.events
                .next_if(|(event, _)| matches!(event, Event::SoftBreak));
        }
    }

    fn html_block(&mut self) {
        let mut html = String::new();
        for (event, _) in self.events.by_ref() {
            // There is nothing else in it.
            if let Event::Html(line) = &event {
                html.push_str(line);
            } else if matches!(event, Event::End(TagEnd::HtmlBlock)) {
                break;
            }
        }
        let html = without_comments(&html, self.changed);
        if html.trim().is_empty() {
            return;
        }
        // The beginning and the end of a toggle have their effect whatever stands beside them.
        for (piece, is_toggle) in toggle::pieces(&html) {
            match is_toggle {
                true => self.html_as_it_is(piece),
                false => self.html_piece(piece),
            }
        }
    }

    /// Some HTML that begins and ends no toggle.
    fn html_piece(&mut self, html: &str) {
        let Some(pictures) = only_pictures(html) else {
            let has_tags = html.lines().any(|line| line.trim().starts_with('<'));
            self.changed
                .count(Changed::HtmlAsText, usize::from(has_tags));
            return self.html_as_it_is(html);
        };
        self.changed
            .count(Changed::PictureVersion, pictures.versions);
        for picture in pictures.all {
            self.event(Event::Start(Tag::Paragraph));
            self.html_picture(picture);
            self.event(Event::End(TagEnd::Paragraph));
        }
    }

    fn html_as_it_is(&mut self, html: &str) {
        self.event(Event::Start(Tag::HtmlBlock));
        self.event(Event::Html(html.to_owned().into()));
        self.event(Event::End(TagEnd::HtmlBlock));
    }

    fn inline_html(&mut self, html: CowStr<'a>) {
        let kept = without_comments(&html, self.changed);
        if kept.is_empty() {
            return;
        }
        if let Some(pictures) = only_pictures(&html) {
            self.changed
                .count(Changed::PictureVersion, pictures.versions);
            pictures
                .all
                .into_iter()
                .for_each(|picture| self.html_picture(picture));
            return;
        }
        if !kept.starts_with("<!--") && !is_known(&html) {
            self.count(Changed::HtmlAsText);
        }
        self.push(Step::Piece(Piece::Html(html)));
    }
}

fn of_github(kind: BlockQuoteKind) -> Look {
    let name = match kind {
        BlockQuoteKind::Note => "note",
        BlockQuoteKind::Tip => "tip",
        BlockQuoteKind::Important => "important",
        BlockQuoteKind::Warning => "warning",
        BlockQuoteKind::Caution => "caution",
    };
    Look::of(name).unwrap_or(Look::NOTE)
}

fn is_inline(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}
