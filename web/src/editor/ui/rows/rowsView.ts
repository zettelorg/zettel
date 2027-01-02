import { type Editor, Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { NodeSelection, Plugin } from "@tiptap/pm/state";

import { parseId } from "@/api/boundary";
import { focusShown } from "@/lib/focus";
import { readStored, writeStored } from "@/lib/storage";

import { idOf } from "../../flat/model";
import { BlockView, type BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { OWN_KEYS } from "../history";
import { backToText } from "../files/controls";
import { pageBlockView } from "../pages/pageViews";
import type { PageDirectory } from "../pages/directory";
import type { DatabasePlace, DatabasePlaces } from "./places";

let keys = 0;

const textOf = (value: unknown): string => (typeof value === "string" ? value : "");

/** As high as it is, until its rows are there, where nobody knows how many there will be. */
const USUAL = 240;
const heightOf = (block: string) => `database-height:${block}`;

/** The rows of a database as a block: an element that somebody else draws in (`places.ts`). */
class RowsView extends BlockView {
  private readonly element = document.createElement("div");
  private readonly places: DatabasePlaces;
  private place: DatabasePlace;
  private sizes: ResizeObserver | null = null;

  constructor(props: BlockViewProps, places: DatabasePlaces) {
    super(props);
    const { element } = this;
    this.places = places;
    element.className = "blk-part blk-rows";
    element.contentEditable = "false";
    element.dataset["blockControl"] = "";
    element.setAttribute(OWN_KEYS, "");
    const had = Number(readStored(heightOf(this.blockId())));
    element.style.minHeight = `${had > 0 ? had : USUAL}px`;
    this.dom.append(element);
    this.place = {
      key: (keys += 1),
      element,
      showView: (view) => this.setAttribute("view", "viewId", view),
      drawn: () => this.drawn(),
      leave: () => backToText({ editor: this.editor, getPos: this.getPos }),
      ...this.named(),
    };
    places.list.set([...places.list.get(), this.place]);
  }

  private blockId = (): string => idOf(this.node) ?? "";

  private named(): Pick<DatabasePlace, "block" | "page" | "view"> {
    const { pageId, viewId } = this.node.attrs;
    return {
      block: idOf(this.node),
      page: parseId("PageId", textOf(pageId)),
      view: parseId("ViewId", textOf(viewId)),
    };
  }

  private drawn(): void {
    if (this.sizes !== null) return;
    this.element.style.minHeight = "";
    this.sizes = new ResizeObserver(() => {
      // To the part of a pixel: the text below would move by what is left out.
      const { height } = this.element.getBoundingClientRect();
      // In a closed toggle it has none.
      if (height > 0) writeStored(heightOf(this.blockId()), String(height));
    });
    this.sizes.observe(this.element);
  }

  protected override changed(before: Node): void {
    if (before.hasMarkup(this.node.type, this.node.attrs)) return;
    const was = this.place;
    this.place = { ...was, ...this.named() };
    this.places.list.set(this.places.list.get().map((one) => (one === was ? this.place : one)));
  }

  destroy(): void {
    this.sizes?.disconnect();
    this.places.list.set(this.places.list.get().filter((one) => one !== this.place));
  }
}

/** Where nobody shows rows, the block is a link to its database. */
export const rowsView = (
  places: DatabasePlaces | null,
  pages: PageDirectory | null,
): MakeBlockView =>
  places === null ? pageBlockView(pages) : (props) => new RowsView(props, places);

/** What the keyboard goes to in such a block: where it was in the table, or whatever there is to press. */
const FIRST = [
  '[role="grid"] [data-active]',
  '[role="grid"] [tabindex="0"], [data-card][tabindex="0"]',
  "button:not(:disabled), a[href]",
];

/** Enter goes into the chosen block. Escape leads out of it again, which is up to whoever draws there. */
function enter(editor: Editor): boolean {
  const { selection } = editor.state;
  if (!(selection instanceof NodeSelection) || selection.node.type.name !== "databaseBlock") {
    return false;
  }
  const block = editor.view.nodeDOM(selection.from);
  if (!(block instanceof HTMLElement)) return false;
  const found = FIRST.map((one) => block.querySelector<HTMLElement>(`.blk-rows :is(${one})`));
  const first = found.find((one) => one !== null);
  if (first === undefined) return false;
  focusShown(first);
  return true;
}

export const RowsKeys = Extension.create({
  name: "rowsKeys",
  // Before Enter makes a line below the block.
  priority: 975,
  addProseMirrorPlugins() {
    const { editor } = this;
    return [
      new Plugin({
        props: { handleKeyDown: (_view, event) => event.key === "Enter" && enter(editor) },
      }),
    ];
  },
});
