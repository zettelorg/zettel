import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { NodeSelection, Plugin } from "@tiptap/pm/state";
import type { NodeView } from "@tiptap/pm/view";

import { parseId } from "@/api/boundary";
import type { PageId } from "@/api/types";

import { glyph } from "../blocks/glyphs";
import { BlockView, type BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { type Names, SOMEBODY } from "../people/directory";
import { type PageDirectory, shownTitle } from "./directory";

/** The id that a node keeps under `name`, if it is one. */
function idIn<Brand extends "PageId" | "UserId">(brand: Brand, name: string, { attrs }: Node) {
  const id: unknown = attrs[name];
  return typeof id === "string" ? parseId(brand, id) : null;
}

const pageOf = (node: Node): PageId | null => idIn("PageId", "pageId", node);

/**
 * A click goes to the page, if this person can read it. With Ctrl, Cmd or Shift the browser opens
 * the address its own way.
 */
function goThere(event: MouseEvent, pages: PageDirectory | null, id: PageId | null): void {
  const entry = id === null ? null : (pages?.find(id) ?? null);
  if (entry && (event.ctrlKey || event.metaKey || event.shiftKey || event.button !== 0)) return;
  event.preventDefault();
  if (entry) pages?.open(entry.id);
}

/** The icon and the title of a page, as this person may see them, kept up to date. */
class PageName {
  readonly link = document.createElement("a");
  private readonly icon = document.createElement("span");
  private readonly title = document.createElement("span");
  private id: PageId | null = null;
  private readonly pages: PageDirectory | null;
  private readonly stop: () => void;

  constructor(pages: PageDirectory | null, className: string) {
    this.pages = pages;
    this.link.className = className;
    this.link.contentEditable = "false";
    this.icon.className = "page-link-icon";
    this.icon.setAttribute("aria-hidden", "true");
    this.link.append(this.icon, this.title);
    this.link.addEventListener("click", (event) => goThere(event, pages, this.id));
    this.stop = pages?.subscribe(() => this.draw()) ?? (() => undefined);
  }

  show(node: Node): void {
    this.id = pageOf(node);
    this.draw();
  }

  private draw(): void {
    const entry = this.id === null ? null : (this.pages?.find(this.id) ?? null);
    this.title.textContent = shownTitle(entry);
    this.icon.replaceChildren(entry?.icon ?? glyph(entry?.isDatabase ? "table" : "file"));
    this.link.toggleAttribute("data-unreadable", entry === null);
    if (entry && this.pages) this.link.href = this.pages.href(entry.id);
    else this.link.removeAttribute("href");
  }

  destroy(): void {
    this.stop();
  }
}

/** A link to a page in a line of text. */
class PageLinkView implements NodeView {
  readonly dom: HTMLElement;
  private readonly name: PageName;
  private node: Node;

  constructor(node: Node, pages: PageDirectory | null) {
    this.node = node;
    this.name = new PageName(pages, "page-link");
    this.dom = this.name.link;
    this.name.show(node);
  }

  update(node: Node): boolean {
    if (node.type !== this.node.type) return false;
    this.node = node;
    this.name.show(node);
    return true;
  }

  ignoreMutation(): boolean {
    return true;
  }

  destroy(): void {
    this.name.destroy();
  }
}

/** A page as a block of its own: a sub-page, or a link that stands alone. */
class PageBlockView extends BlockView {
  private readonly name: PageName;

  constructor(props: BlockViewProps, pages: PageDirectory | null) {
    super(props);
    this.name = new PageName(pages, "blk-page");
    this.name.link.dataset["blockControl"] = "";
    this.dom.append(this.name.link);
    this.name.show(props.node);
  }

  protected override changed(): void {
    this.name.show(this.node);
  }

  destroy(): void {
    this.name.destroy();
  }
}

export const pageBlockView =
  (pages: PageDirectory | null): MakeBlockView =>
  (props) =>
    new PageBlockView(props, pages);

/** "@Ana", as whoever reads it sees her: with her name of today, or as "somebody". */
function mentionView(node: Node, names: Names | undefined): NodeView {
  const dom = document.createElement("span");
  dom.className = "mention";
  const name = document.createElement("bdi");
  dom.append("@", name);
  const user = idIn("UserId", "userId", node);
  const draw = () => {
    name.textContent = (user && names?.find(user)) ?? SOMEBODY;
  };
  draw();
  const stop = names?.subscribe(draw);
  return { dom, destroy: () => stop?.() };
}

interface NamesInLines {
  pages: PageDirectory | null;
  /** Who knows what people are called, if that is not the directory of pages. */
  people?: Names;
}

/** Draws the links to pages and the people that stand in a line, and opens a chosen page with Enter. */
export const PageLinks = Extension.create<NamesInLines>({
  name: "pageLinks",
  addOptions: () => ({ pages: null }),
  addProseMirrorPlugins() {
    const { pages, people = pages?.people } = this.options;
    return [
      new Plugin({
        props: {
          nodeViews: {
            pageLink: (node) => new PageLinkView(node, pages),
            mention: (node) => mentionView(node, people),
          },
          handleKeyDown: ({ state: { selection } }, event) => {
            const id =
              event.key === "Enter" && selection instanceof NodeSelection
                ? pageOf(selection.node)
                : null;
            const entry = id === null ? null : (pages?.find(id) ?? null);
            if (entry) pages?.open(entry.id);
            return entry !== null;
          },
        },
      }),
    ];
  },
});
