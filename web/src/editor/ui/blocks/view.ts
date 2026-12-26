import { type Editor, getRenderedAttributes } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { NodeView, ViewMutationRecord } from "@tiptap/pm/view";

import { readIndent } from "../../schema/attributes";
import { asOneStep, type StepName } from "../steps";

export interface BlockViewProps {
  node: Node;
  editor: Editor;
  /** Where the block is now. `undefined` once it is gone. */
  getPos: () => number | undefined;
}

type Attributes = Record<string, string>;

/** What the node writes on its element, without its style: decorations write there as well. */
function attributesOf(editor: Editor, node: Node): Attributes {
  const rendered: Record<string, unknown> = getRenderedAttributes(
    node,
    editor.extensionManager.attributes,
  );
  const attributes: Attributes = {};
  for (const [name, value] of Object.entries(rendered)) {
    const isPlain = ["string", "number", "boolean"].includes(typeof value);
    if (name !== "style" && isPlain) attributes[name] = String(value);
  }
  return attributes;
}

/**
 * The element of a block. ProseMirror alone would make a new one whenever an attribute changes,
 * which ends the word somebody composes in it and loses the focus of a control. This one stays, and
 * only what differs is written.
 */
export abstract class BlockView implements NodeView {
  readonly dom: HTMLElement;
  protected node: Node;
  protected readonly editor: Editor;
  protected readonly getPos: () => number | undefined;
  private shown: Attributes = {};

  constructor({ node, editor, getPos }: BlockViewProps) {
    this.node = node;
    this.editor = editor;
    this.getPos = getPos;
    this.dom = document.createElement("div");
    this.dom.className = "blk";
    this.dom.dataset["block"] = node.type.name;
    this.writeAttributes();
  }

  /** Where the text is, for a block that has some. */
  contentDOM?: HTMLElement;

  update(node: Node): boolean {
    if (node.type !== this.node.type) return false;
    const before = this.node;
    this.node = node;
    if (!before.hasMarkup(node.type, node.attrs, node.marks)) this.writeAttributes();
    this.changed(before);
    return true;
  }

  /** The node is another one, or what it is decorated with. */
  protected changed(_before: Node): void {
    // Nothing more to draw.
  }

  private writeAttributes(): void {
    const next = attributesOf(this.editor, this.node);
    for (const name of Object.keys(this.shown)) {
      if (!(name in next)) this.dom.removeAttribute(name);
    }
    for (const [name, value] of Object.entries(next)) {
      if (this.shown[name] !== value) this.dom.setAttribute(name, value);
    }
    this.shown = next;
    // Under a name of its own: a decoration that corrects the indent sets `--indent` and wins.
    this.dom.style.setProperty("--own-indent", String(readIndent(this.node.attrs["indent"])));
  }

  /** ProseMirror reads only what happens in the text. */
  ignoreMutation(mutation: ViewMutationRecord): boolean {
    if (mutation.type === "selection") return false;
    const text = this.contentDOM;
    if (!text?.contains(mutation.target)) return true;
    return text === mutation.target && mutation.type === "attributes";
  }

  /** What a control of the block is clicked or typed with never reaches the text. */
  stopEvent(event: Event): boolean {
    const { target } = event;
    return target instanceof Element && target.closest("[data-block-control]") !== null;
  }

  /**
   * Changes an attribute of this block, which never touches its text: as a step of its own for undo,
   * and not at all on a page that may only be read.
   */
  protected setAttribute(step: StepName, name: string, value: unknown): void {
    asOneStep(this.editor, step, () => {
      const pos = this.getPos();
      if (pos === undefined) return;
      const { state, view } = this.editor;
      view.dispatch(state.tr.setNodeAttribute(pos, name, value));
    });
  }
}

/** A control inside a block: not text, not a tab stop, and a click on it keeps the caret. */
export function control<Tag extends "button" | "span" | "div">(tag: Tag, className: string) {
  const element = document.createElement(tag);
  element.className = className;
  element.contentEditable = "false";
  element.dataset["blockControl"] = "";
  if (element instanceof HTMLButtonElement) {
    element.type = "button";
    element.tabIndex = -1;
    element.addEventListener("mousedown", (event) => event.preventDefault());
  }
  return element;
}
