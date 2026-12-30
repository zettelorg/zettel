import { parseText, timestamp } from "@/api/boundary";
import type {
  CreatedPage,
  MarkdownBody,
  Page,
  PageNode,
  Position,
  Space,
  TreePage,
} from "@/api/types";

import { testId, testTime } from "./ids";

/**
 * Pages and spaces for a test, as the server sends them. For every screen that shows pages: the
 * tree itself, and whatever lists some of them.
 */

/** A position for a test, as it comes in a response: `testPosition("a0")`. */
export function testPosition(text: string): Position {
  const position = parseText("Position", text);
  if (position === null) throw new Error(`"${text}" is no position`);
  return position;
}

/** Page `n` at the top of space 1, in the order of the numbers. */
export function aNode(n: number, changes: Partial<PageNode> = {}): PageNode {
  return {
    id: testId("PageId", n),
    kind: "page",
    space_id: testId("SpaceId", 1),
    placement: { at: "root" },
    position: testPosition(n.toString(36).padStart(6, "0")),
    title: `Page ${n}`,
    other_names: [],
    icon: null,
    level: "edit",
    updated_at: testTime("2026-12-01T09:00:00Z"),
    edited_by: null,
    is_public: false,
    ...changes,
  };
}

const whereIs = ({ id }: PageNode): Pick<CreatedPage, "path" | "url"> => ({
  path: [{ step: "space", name: "Space 1" }],
  url: `https://notes.example.org/w/family/p/${id.replaceAll("-", "")}`,
});

/** What the server answers to whoever has just made this page: that, and where it is. */
export const asMade = (page: Page): CreatedPage => ({ ...page, ...whereIs(page.node) });

/** A page without text as it is read. */
export function aMarkdownBody(node: PageNode): MarkdownBody {
  const version = parseText("MarkdownVersion", "1".repeat(64));
  if (version === null) throw new Error("no version of a page");
  const { id, title, icon, updated_at } = node;
  return {
    ...whereIs(node),
    id,
    title,
    icon,
    tags: [],
    edited_at: updated_at,
    subpages: { count: 0, pages: [] },
    version,
    markdown: "",
    part: 1,
    parts: 1,
    loses: [],
  };
}

/** Page `n` below page `parent`. */
export function aChild(n: number, parent: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { placement: { at: "child", parent_id: testId("PageId", parent) }, ...changes });
}

/** Page `n` below something the reader may not see. */
export function aDetached(n: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { placement: { at: "detached" }, position: null, ...changes });
}

/** Team space `n`, in the order of the numbers. */
export function aSpace(n: number, changes: Partial<Space> = {}): Space {
  return {
    id: testId("SpaceId", n),
    kind: { kind: "team" },
    name: `Space ${n}`,
    icon: null,
    position: testPosition(n.toString(36).padStart(6, "0")),
    level: "edit",
    assistant: "open",
    ...changes,
  };
}

/** One part of the tree as the server sends it. */
export function aPart(pages: readonly PageNode[], next: PageNode | null = null): TreePage {
  return { pages: [...pages], next: next?.id ?? null };
}

/**
 * A workspace of `count` pages for tests of speed: `perParent` pages at the top of space 1, and
 * below each page as many again, level by level.
 */
export function manyNodes(count: number, perParent = 10): PageNode[] {
  const nodes: PageNode[] = [];
  const updated_at = timestamp(new Date("2026-12-01T09:00:00Z"));
  for (let n = 1; n <= count; n += 1) {
    const parent = Math.floor((n - 1) / perParent);
    nodes.push(parent === 0 ? aNode(n, { updated_at }) : aChild(n, parent, { updated_at }));
  }
  return nodes;
}
