import type { Node } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";

import { type NearWatch, watchNear } from "@/ui/shown/near";

const CODE = '[data-block="codeBlock"]';

/** How far an element is from the middle of the window. */
function distance(element: Element): number {
  const { top, bottom } = element.getBoundingClientRect();
  const middle = window.innerHeight / 2;
  return Math.max(top - middle, middle - bottom, 0);
}

/** The block that an element of the page draws, or `null` once it is gone. */
function blockOf(view: EditorView, element: Element): Node | null {
  if (!view.dom.contains(element)) return null;
  const at = view.state.doc.resolve(view.posAtDOM(element, 0));
  return at.depth === 0 ? at.nodeAfter : at.node(1);
}

/**
 * Gives `draw` the code blocks of a page that are near the screen, each once: one in a picture of the page, and the one
 * next to the middle of the window first. One that is far again before its turn has come waits until it is near
 * again, so whoever goes through a long page quickly waits for nothing. `draw` says whether that took any work.
 */
export class NearCode {
  private readonly view: EditorView;
  private readonly draw: (node: Node) => boolean;
  private readonly watched = new WeakSet<Element>();
  /** What is near now. */
  private readonly close = new Set<Element>();
  /** What of that has yet to be drawn. */
  private readonly waiting = new Set<Element>();
  private around: NearWatch | null = null;
  private frame: number | null = null;
  private isNew = false;

  constructor(view: EditorView, draw: (node: Node) => boolean) {
    this.view = view;
    this.draw = draw;
  }

  /** There may be code that is not watched yet. */
  look(): void {
    this.isNew = true;
    this.soon();
  }

  stop(): void {
    this.around?.stop();
    this.close.clear();
    this.waiting.clear();
    if (this.frame !== null) cancelAnimationFrame(this.frame);
  }

  private soon(): void {
    this.frame ??= requestAnimationFrame(this.step);
  }

  private readonly step = (): void => {
    this.frame = null;
    if (this.isNew) this.find();
    let isDrawn = false;
    while (!isDrawn && this.waiting.size > 0) isDrawn = this.drawNearest();
    if (this.waiting.size > 0) this.soon();
  };

  private drawNearest(): boolean {
    const [element] = [...this.waiting].sort((one, other) => distance(one) - distance(other));
    if (!element) return false;
    this.waiting.delete(element);
    const node = blockOf(this.view, element);
    return node !== null && this.draw(node);
  }

  private readonly heard = (element: Element, isNear: boolean): void => {
    if (isNear) {
      this.close.add(element);
      this.waiting.add(element);
      this.soon();
    } else {
      this.close.delete(element);
      this.waiting.delete(element);
    }
  };

  /**
   * Elements that came since the last time, and those that are near: the element of a block becomes that of another one
   * which takes its place, and the browser says nothing of an element that stays where it is.
   */
  private find(): void {
    this.isNew = false;
    this.around ??= watchNear(this.view.dom, this.heard);
    for (const element of this.view.dom.querySelectorAll(CODE)) {
      if (this.close.has(element)) this.waiting.add(element);
      if (this.watched.has(element)) continue;
      this.watched.add(element);
      this.around.watch(element);
    }
  }
}
