import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";

import { idOf, indexAt } from "../../flat/model";
import { closedToggles, flipToggle } from "../../flat/outlinePlugin";
import { displayKind, displayLevel, type TextKind } from "../../schema/kinds";
import { shownLink } from "../../schema/shownLink";
import { openWhileCaretIn } from "../shown/source";
import { createStore, type Store } from "../store";
import { glyph } from "./glyphs";
import {
  type BlockPart,
  type BlockPartProps,
  type Mounted,
  mountPart,
  type Portals,
} from "./portals";
import { BlockView, type BlockViewProps, control } from "./view";

/**
 * What shows a line that is one link as something else: a preview of where it leads, or what the
 * other site shows of it. Without it, such a line is its text.
 */
export interface LinkShowing {
  portals: Portals;
  /** What draws that for one block. `isOpen` says whether the line itself is to be seen. */
  part: (editor: Editor, isOpen: Store<boolean>) => BlockPart;
}

interface DrawnLink {
  part: Mounted;
  stop: () => void;
}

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
  link_preview: "Paste a link",
  embed: "Paste a link",
};

type Mark = "check" | "twist" | "icon";

const MARKS: Partial<Record<TextKind, Mark>> = {
  todo: "check",
  toggle: "twist",
  callout: "icon",
  heading: "twist",
};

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
  private readonly showing: LinkShowing | null;
  private link: DrawnLink | null = null;

  constructor(props: BlockViewProps, showing: LinkShowing | null = null) {
    super(props);
    this.showing = showing;
    // The side a block begins on follows its own first letter.
    this.dom.dir = "auto";
    this.contentDOM = document.createElement("div");
    this.contentDOM.className = "blk-text";
    this.dom.append(this.contentDOM);
    this.draw();
  }

  /** What a line that is a link shows is that line's own: a player would start over for another block, and be its. */
  override update(node: Node): boolean {
    if (this.link && idOf(node) !== idOf(this.node)) return false;
    return super.update(node);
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
    this.drawLink();
  }

  /**
   * The kind is in the document, and so is the link: whether the line is shown as something else
   * follows from the two, here and for everybody else, and is asked again with every change.
   */
  private drawLink(): void {
    const shown = this.showing && shownLink(this.node);
    if (!this.showing || !shown) {
      this.endLink();
      return;
    }
    this.link ??= this.beginLink(this.showing);
    this.link.part.set(this.partProps());
    if (this.dom.dataset["shows"] !== shown.show) this.dom.dataset["shows"] = shown.show;
  }

  private partProps(): BlockPartProps {
    return {
      node: this.node,
      setAttribute: (step, name, value) => this.setAttribute(step, name, value),
      getPos: this.getPos,
    };
  }

  /** The line is to be seen while the caret is in it: nobody types where nothing is seen. */
  private beginLink({ portals, part: partFor }: LinkShowing): DrawnLink {
    const isOpen = createStore(false);
    const part = mountPart(portals, partFor(this.editor, isOpen), this.partProps());
    part.element.classList.add("blk-link");
    // Words of ours, which must not decide the side that the line itself begins on.
    part.element.dir = "ltr";
    this.dom.insertBefore(part.element, this.contentDOM);
    const drawLine = () => this.dom.toggleAttribute("data-line-closed", !isOpen.get());
    const stops = [openWhileCaretIn(this.editor, this.getPos, isOpen), isOpen.subscribe(drawLine)];
    drawLine();
    return { part, stop: () => stops.forEach((stop) => stop()) };
  }

  private endLink(): void {
    if (!this.link) return;
    this.link.stop();
    this.link.part.remove();
    this.link = null;
    this.dom.removeAttribute("data-shows");
    this.dom.removeAttribute("data-line-closed");
  }

  destroy(): void {
    this.endLink();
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
