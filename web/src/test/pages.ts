import { parseText, timestamp } from "@/api/boundary";
import { placeIn, type PlaceNow } from "@/api/place";
import type {
  Page,
  PageId,
  PageNode,
  Position,
  Space,
  SpaceId,
  TrashedPages,
  TrashPages,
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

/** The space that a page of a test is in, unless the test says another one. */
const SPACE = testId("SpaceId", 1);

/** Where a page is that stands at the top of a space. `null`: of one that its reader cannot open. */
export const atTop = (space: SpaceId | null = SPACE): PlaceNow =>
  space === null
    ? { parent_page_id: null, space_id: null, in_space_id: null, detached: false }
    : placeIn({ in: "space", space_id: space }, undefined);

/** Where a page is that stands in another one. */
export const inPage = (parent: PageId, space: SpaceId | null = SPACE): PlaceNow =>
  placeIn({ in: "page", page_id: parent }, { in_space_id: space });

/** Where a page is that stands in one that its reader cannot open. */
export const detached = (space: SpaceId | null = SPACE): PlaceNow => ({
  parent_page_id: null,
  space_id: null,
  in_space_id: space,
  detached: true,
});

/** Page `n` at the top of space 1, in the order of the numbers. */
export function aNode(n: number, changes: Partial<PageNode> = {}): PageNode {
  return {
    id: testId("PageId", n),
    kind: "page",
    ...atTop(),
    sort_key: testPosition(n.toString(36).padStart(6, "0")),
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

/** What the server says of where a page is, beside the page: at the top of space 1. */
export const whereIs = ({ id }: Pick<PageNode, "id">): Pick<Page, "path" | "url"> => ({
  path: [{ step: "space", name: "Space 1" }],
  url: `https://notes.example.org/w/family/p/${id.replaceAll("-", "")}`,
});

/** What the server answers when it has put the page `id` in the trash, whatever page it is. */
export function pageInTrash(id: PageId): Page {
  const node = aNode(1, { id });
  const at = testTime("2026-12-22T10:00:00Z");
  const state = { state: "trashed", at, by: null } as const;
  return { ...node, state, created_by: null, created_at: node.updated_at, ...whereIs(node) };
}

/** The same for several pages in one request, none of which is below another one. */
export const pagesInTrash = ({ page_ids }: TrashPages): TrashedPages => ({
  pages: page_ids.map((id) => ({
    id,
    title: "",
    icon: null,
    kind: "page",
    at: testTime("2026-12-22T10:00:00Z"),
    by: null,
    level: "edit",
    restore: "original",
  })),
  went_along: [],
});

/** Page `n` below page `parent`. */
export function aChild(n: number, parent: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { ...inPage(testId("PageId", parent)), ...changes });
}

/** Page `n` below something the reader may not see. */
export function aDetached(n: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { ...detached(), sort_key: null, ...changes });
}

/** Team space `n`, in the order of the numbers. */
export function aSpace(n: number, changes: Partial<Space> = {}): Space {
  return {
    id: testId("SpaceId", n),
    kind: { kind: "team" },
    name: `Space ${n}`,
    icon: null,
    sort_key: testPosition(n.toString(36).padStart(6, "0")),
    level: "edit",
    assistant: "open",
    ...changes,
  };
}

/** One part of the tree as the server sends it. */
export function aPart(pages: readonly PageNode[], next: PageNode | null = null): TreePage {
  return { items: [...pages], next: next?.id ?? null };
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
