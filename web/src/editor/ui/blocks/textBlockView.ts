import type { Node } from "@tiptap/pm/model";

import { idOf, indexAt } from "../../flat/model";
import { closedToggles, flipToggle } from "../../flat/outlinePlugin";
import { displayKind, displayLevel, type TextKind } from "../../schema/kinds";
import { glyph } from "./glyphs";
import { BlockView, type BlockViewProps, control } from "./view";

/** What an empty block says it is for. A paragraph says it only where the caret is. */
const PLACEHOLDERS: Record<TextKind, string> = {
  paragraph: "Type / for blocks",
  heading: "Heading",
  bulleted: "List",
  numbered: "List",
  todo: "To-do",
  toggle: "Toggle",
  quote: "Quote",
  callout: "Callout",
};

type Mark = "check" | "twist" | "icon";

const MARKS: Partial<Record<TextKind, Mark>> = { todo: "check", toggle: "twist", callout: "icon" };

function placeholderOf(node: Node): string {
  const kind = displayKind(node.attrs["kind"]);
  return kind === "heading" ? `Heading ${displayLevel(node.attrs["level"])}` : PLACEHOLDERS[kind];
}

/**
 * A line of text of any kind. The kind is an attribute, so a to-do that becomes a heading keeps its
 * element and its text: only the box in front of it goes.
 */
export class TextBlockView extends BlockView {
  override readonly contentDOM: HTMLElement;
  private mark: Mark | null = null;
  private control: HTMLElement | null = null;

  constructor(props: BlockViewProps) {
    super(props);
    // The side a block begins on follows its own first letter.
    this.dom.dir = "auto";
    this.contentDOM = document.createElement("div");
    this.contentDOM.className = "blk-text";
    this.dom.append(this.contentDOM);
    this.draw();
  }

  protected override changed(): void {
    this.draw();
  }

  private draw(): void {
    const { node } = this;
    this.dom.toggleAttribute("data-empty", node.content.size === 0);
    // Written only when it is another one: this runs for every letter typed in the block.
    const placeholder = placeholderOf(node);
    if (this.contentDOM.dataset["placeholder"] !== placeholder) {
      this.contentDOM.dataset["placeholder"] = placeholder;
    }
    const mark = MARKS[displayKind(node.attrs["kind"])] ?? null;
    if (mark !== this.mark) this.replaceControl(mark);
    this.drawState();
  }

  private replaceControl(mark: Mark | null): void {
    this.control?.remove();
    this.mark = mark;
    this.control = mark === null ? null : this.makers[mark]();
    if (this.control) this.dom.prepend(this.control);
  }

  private readonly makers: Record<Mark, () => HTMLElement> = {
    check: () => {
      const box = control("button", "blk-check");
      box.setAttribute("role", "checkbox");
      box.setAttribute("aria-label", "Done");
      box.append(glyph("check"));
      box.addEventListener("click", () => {
        this.setAttribute("tick", "checked", this.node.attrs["checked"] === true ? null : true);
      });
      return box;
    },
    twist: () => {
      const twist = control("button", "blk-twist");
      twist.setAttribute("aria-label", "Show what is below");
      twist.append(glyph("chevron"));
      twist.addEventListener("click", () => this.flip());
      return twist;
    },
    icon: () => {
      const icon = control("span", "blk-icon");
      icon.setAttribute("aria-hidden", "true");
      return icon;
    },
  };

  private flip(): void {
    const pos = this.getPos();
    if (pos === undefined) return;
    const { state, view } = this.editor;
    flipToggle(indexAt(state.doc, pos))(state, (tr) => view.dispatch(tr));
  }

  private readonly states: Record<Mark, (control: HTMLElement) => void> = {
    check: (box) => {
      const checked = String(this.node.attrs["checked"] === true);
      if (box.getAttribute("aria-checked") !== checked) box.setAttribute("aria-checked", checked);
    },
    twist: (twist) => {
      const id = idOf(this.node);
      const isClosed = id !== null && closedToggles(this.editor.state).has(id);
      twist.setAttribute("aria-expanded", String(!isClosed));
    },
    icon: (icon) => {
      const emoji: unknown = this.node.attrs["icon"];
      icon.replaceChildren(typeof emoji === "string" && emoji !== "" ? emoji : glyph("info"));
    },
  };

  private drawState(): void {
    if (this.mark && this.control) this.states[this.mark](this.control);
  }
}
