import type { PageId, PageNode, ParentRef } from "@/api/types";

/**
 * The pages of a workspace as the reader may see them, and what each one is in. A tree is never
 * changed: `patchTree` gives the next one, which shares every list of siblings it did not touch.
 */

/**
 * What a page is listed under: the top of a space, another page, or "Shared with me" for a page
 * whose place the reader may not know.
 */
export type TreeParent = ParentRef | { in: "shared" };

export interface Tree {
  readonly byId: ReadonlyMap<PageId, PageNode>;
  /** The pages directly in `parent`, in the order they are shown. Empty for an unknown parent. */
  childrenOf(parent: TreeParent): readonly PageNode[];
  /** The pages above `id`, outermost first, without the page itself. */
  ancestors(id: PageId): readonly PageNode[];
}

/** The lists of siblings, by `parentKey`. */
type Lists = ReadonlyMap<string, readonly PageNode[]>;

const SHARED = "shared";

/** One text per parent, to look its pages up by. */
export function parentKey(parent: TreeParent): string {
  switch (parent.in) {
    case "space":
      return `s:${parent.space_id}`;
    case "page":
      return `p:${parent.page_id}`;
    case "shared":
      return SHARED;
  }
}

/**
 * Where the tree lists a page. A detached page, and one at the top of a space the reader cannot
 * open, are listed under what was shared with them: nothing says where they really are.
 */
export function parentOf(node: PageNode): TreeParent {
  switch (node.placement.at) {
    case "child":
      return { in: "page", page_id: node.placement.parent_id };
    case "root":
      return node.space_id === null ? { in: "shared" } : { in: "space", space_id: node.space_id };
    case "detached":
      return { in: "shared" };
  }
}

const byText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/**
 * Siblings in the server's order: positions compare as text, code unit by code unit, which for
 * their ASCII is byte by byte. A page without a position has no place among them and comes last.
 */
function byPosition(a: PageNode, b: PageNode): number {
  if (a.position === null || b.position === null) {
    return Number(a.position === null) - Number(b.position === null) || byText(a.id, b.id);
  }
  return byText(a.position, b.position) || byText(a.id, b.id);
}

const titles = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** What was shared has no order of its own, so it is listed by title. */
function byTitle(a: PageNode, b: PageNode): number {
  return titles.compare(a.title, b.title) || byText(a.id, b.id);
}

const orderIn = (key: string) => (key === SHARED ? byTitle : byPosition);

/** The pages above `id`. It ends at a parent that is not loaded, and at a page it has seen. */
function pathTo(byId: ReadonlyMap<PageId, PageNode>, id: PageId): PageNode[] {
  const path: PageNode[] = [];
  const seen = new Set<PageId>([id]);
  let node = byId.get(id);
  while (node?.placement.at === "child") {
    const parent = byId.get(node.placement.parent_id);
    if (parent === undefined || seen.has(parent.id)) break;
    seen.add(parent.id);
    path.unshift(parent);
    node = parent;
  }
  return path;
}

const none: readonly PageNode[] = [];

/**
 * `pages` and every page below one of them that the tree holds, each once and those that were asked
 * for first. The rows of a database are among them, which `childrenOf` does not list: whatever is
 * moved or goes to the trash takes them along. It reads the whole tree, once for all of them.
 */
export function subtreesOf(tree: Tree, pages: readonly PageId[]): PageId[] {
  const below = new Map<PageId, PageId[]>();
  for (const node of tree.byId.values()) {
    if (node.placement.at !== "child") continue;
    const siblings = below.get(node.placement.parent_id);
    if (siblings === undefined) below.set(node.placement.parent_id, [node.id]);
    else siblings.push(node.id);
  }
  const ids = new Set(pages);
  // The set grows while it is read: each page adds the pages below it.
  for (const page_id of ids) for (const child of below.get(page_id) ?? []) ids.add(child);
  return [...ids];
}

class Model implements Tree {
  readonly byId: ReadonlyMap<PageId, PageNode>;
  readonly lists: Lists;

  constructor(byId: ReadonlyMap<PageId, PageNode>, lists: Lists) {
    this.byId = byId;
    this.lists = lists;
  }

  /**
   * A database lists nothing below it. Its rows are pages, but it shows them itself, a part at a
   * time, and the tree holds only those that a screen showed: listed here, those few would stand
   * below the database as if they were all, wherever pages are listed.
   */
  childrenOf(parent: TreeParent): readonly PageNode[] {
    if (parent.in === "page" && this.byId.get(parent.page_id)?.kind === "database") return none;
    return this.lists.get(parentKey(parent)) ?? none;
  }

  ancestors(id: PageId): readonly PageNode[] {
    return pathTo(this.byId, id);
  }
}

export function buildTree(nodes: Iterable<PageNode>): Tree {
  const byId = new Map<PageId, PageNode>();
  const lists = new Map<string, PageNode[]>();
  for (const node of nodes) byId.set(node.id, node);
  for (const node of byId.values()) {
    const key = parentKey(parentOf(node));
    const list = lists.get(key);
    if (list === undefined) lists.set(key, [node]);
    else list.push(node);
  }
  for (const [key, list] of lists) list.sort(orderIn(key));
  return new Model(byId, lists);
}

/** Where `node` goes in `list`, which is in `order`. */
function placeOf(
  list: readonly PageNode[],
  node: PageNode,
  order: (a: PageNode, b: PageNode) => number,
) {
  let low = 0;
  let high = list.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    const at = list[middle];
    if (at !== undefined && order(at, node) < 0) low = middle + 1;
    else high = middle;
  }
  return low;
}

/** Puts `node` into the list of `parent` where the order of that list wants it. */
export function insertInOrder(parent: TreeParent, list: PageNode[], node: PageNode): void {
  list.splice(placeOf(list, node, orderIn(parentKey(parent))), 0, node);
}

/** One list of siblings without the pages that left it, and with those that came. */
function relist(
  key: string,
  before: readonly PageNode[],
  gone: ReadonlySet<PageId>,
  come: readonly PageNode[],
): PageNode[] {
  const order = orderIn(key);
  const list = before.filter((node) => !gone.has(node.id));
  for (const node of come) list.splice(placeOf(list, node, order), 0, node);
  return list;
}

/** What a change does to the lists: which lose pages, and which gain which. */
function sortChange(
  byId: Map<PageId, PageNode>,
  changed: readonly PageNode[],
  removed: readonly PageId[],
) {
  const gone = new Set<PageId>();
  const come = new Map<string, PageNode[]>();
  const leave = (id: PageId) => {
    const old = byId.get(id);
    if (old === undefined) return;
    gone.add(id);
    const key = parentKey(parentOf(old));
    if (!come.has(key)) come.set(key, []);
  };
  for (const id of removed) {
    leave(id);
    byId.delete(id);
  }
  // The last word about a page counts, when one change names it twice.
  for (const node of new Map(changed.map((node) => [node.id, node])).values()) {
    leave(node.id);
    byId.set(node.id, node);
    const key = parentKey(parentOf(node));
    come.set(key, [...(come.get(key) ?? []), node]);
  }
  return { gone, come };
}

/**
 * The tree after a change: `changed` pages are added or replaced, wherever they were, and
 * `removed` ones are gone. It copies the index of all pages, and sorts nothing: each page is put
 * into its list where it belongs.
 */
export function patchTree(
  tree: Tree,
  changed: readonly PageNode[],
  removed: readonly PageId[],
): Tree {
  if (!(tree instanceof Model)) return patchTree(buildTree(tree.byId.values()), changed, removed);
  if (changed.length === 0 && !removed.some((id) => tree.byId.has(id))) return tree;
  const byId = new Map(tree.byId);
  const { gone, come } = sortChange(byId, changed, removed);
  const lists = new Map(tree.lists);
  for (const [key, nodes] of come) {
    const list = relist(key, lists.get(key) ?? none, gone, nodes);
    if (list.length === 0) lists.delete(key);
    else lists.set(key, list);
  }
  return new Model(byId, lists);
}

/**
 * The tree with these lists of siblings in place of its own, for showing a change the server has
 * not answered yet: the order is the one given, whatever the positions say.
 */
export function withLists(
  tree: Tree,
  nodes: readonly PageNode[],
  lists: ReadonlyMap<string, readonly PageNode[]>,
): Tree {
  if (!(tree instanceof Model)) return withLists(buildTree(tree.byId.values()), nodes, lists);
  const byId = new Map(tree.byId);
  for (const node of nodes) byId.set(node.id, node);
  const next = new Map(tree.lists);
  for (const [key, list] of lists) {
    if (list.length === 0) next.delete(key);
    else next.set(key, list);
  }
  return new Model(byId, next);
}
