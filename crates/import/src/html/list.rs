//! Lists and to-do items.

use super::Converter;
use super::dom::NodeId;
use super::kind::ListKind;
use super::line::{Flow, Style, contain};
use super::style::declarations;
use crate::document::{Block, Numbering, TaskState, TextKind};
use crate::text::shorten;
use crate::warning::Warning;

/// The attribute that holds a to-do state other than open and done.
const TASK_STATE: &str = "data-trilium-task-state";

impl<'a> Converter<'a> {
    pub(super) fn list(&mut self, id: NodeId, list: ListKind, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        // Settled once: looking it up for every item would take quadratic time.
        let is_todo = dom.has_class(id, "todo-list");
        let mut numbering = Numbering::StartAt(
            dom.attribute(id, "start")
                .and_then(|start| start.trim().parse().ok())
                .unwrap_or(1),
        );
        self.list_layout(id, list);
        let mut items: Vec<Block> = Vec::new();
        for child in dom.children(id) {
            if dom.tag(child) == "li" {
                let kind = match list {
                    _ if is_todo => TextKind::ToDo(TaskState::Open),
                    ListKind::Bulleted => TextKind::Bulleted,
                    ListKind::Numbered => {
                        TextKind::Numbered(std::mem::replace(&mut numbering, Numbering::Continue))
                    }
                };
                if list == ListKind::Numbered && dom.attribute(child, "value").is_some() {
                    self.formatting_lost("value");
                }
                let kind = self.item_kind(child, kind);
                let blocks = self.blocks(child, style);
                items.push(contain(kind, blocks));
                continue;
            }
            // Not valid, but common: a nested list next to the item it belongs to.
            let mut stray = Flow::default();
            self.node(child, style, &mut stray);
            match items.last_mut() {
                Some(Block::Text(item)) => item.children.extend(self.finish(stray)),
                Some(
                    Block::Code(_)
                    | Block::Divider
                    | Block::Table(_)
                    | Block::Image(_)
                    | Block::File(_)
                    | Block::Database { .. },
                )
                | None => flow.append(self.finish(stray)),
            }
        }
        flow.append(items);
    }

    /// Reports how the items of a list are marked or counted, if that is in an unusual way.
    fn list_layout(&mut self, id: NodeId, list: ListKind) {
        let dom = self.dom;
        for name in ["type", "reversed"] {
            if dom.attribute(id, name).is_some_and(|value| value != "1") {
                self.formatting_lost(name);
            }
        }
        let usual = match list {
            ListKind::Bulleted => "disc",
            ListKind::Numbered => "decimal",
        };
        let style = declarations(dom.style(id)).find(|(property, _)| property == "list-style-type");
        if style.is_some_and(|(_, value)| value != usual) {
            self.formatting_lost("list-style-type");
        }
    }

    /// The kind of an item, which is `usual` unless it turns out to be a to-do.
    fn item_kind(&mut self, item: NodeId, usual: TextKind) -> TextKind {
        let checkbox = self.checkbox(item);
        if checkbox.is_none() && !matches!(usual, TextKind::ToDo(_)) {
            return usual;
        }
        self.used_checkboxes.extend(checkbox);
        TextKind::ToDo(self.task_state(item, checkbox))
    }

    /// The item's own checkbox, not one of a nested item.
    fn checkbox(&self, item: NodeId) -> Option<NodeId> {
        self.own_nodes(item).find(|node| self.is_checkbox(*node))
    }

    /// The nodes of an item without those of nested lists.
    fn own_nodes(&self, item: NodeId) -> impl Iterator<Item = NodeId> {
        self.dom.subtree_pruned(item, |node| {
            !matches!(self.dom.tag(node), "ul" | "ol" | "menu")
        })
    }

    fn is_checkbox(&self, id: NodeId) -> bool {
        self.dom.tag(id) == "input"
            && self
                .dom
                .attribute(id, "type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox"))
    }

    fn task_state(&mut self, item: NodeId, checkbox: Option<NodeId>) -> TaskState {
        let is_checked =
            checkbox.is_some_and(|checkbox| self.dom.attribute(checkbox, "checked").is_some());
        let named = self
            .own_nodes(item)
            .find_map(|node| self.dom.attribute(node, TASK_STATE));
        match named {
            None | Some("" | "none" | "done") => match is_checked || named == Some("done") {
                true => TaskState::Done,
                false => TaskState::Open,
            },
            Some(state) => {
                let state = shorten(state);
                self.warn(Warning::CustomTaskState {
                    state: state.clone(),
                });
                TaskState::Custom(state)
            }
        }
    }

    pub(super) fn input(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        if let Some(value) = self.input_value(id) {
            flow.word(value, style);
        }
    }

    /// What was typed into a form field, to be kept as text. A checkbox that is the state of its list
    /// item needs no mention; the state of any other is lost.
    pub(super) fn input_value(&mut self, id: NodeId) -> Option<&'a str> {
        let dom = self.dom;
        if self.used_checkboxes.contains(&id) {
            return None;
        }
        let kind = dom.attribute(id, "type").unwrap_or_default();
        if kind.eq_ignore_ascii_case("checkbox") || kind.eq_ignore_ascii_case("radio") {
            self.warn(Warning::CheckboxLost);
            return None;
        }
        self.unsupported(id);
        dom.attribute(id, "value")
    }
}
