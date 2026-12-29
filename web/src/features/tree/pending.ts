import { parseId, timestamp } from "@/api/boundary";
import type { Icon, PageId, PageNode, PageOrder, PageTitle, ParentRef } from "@/api/types";
import { randomUuid } from "@/lib/random-uuid";

import { insertInOrder, parentKey, parentOf, withLists, type Tree, type TreeParent } from "./model";

/**
 * A change the person made that the server has not answered yet. The sidebar shows the tree with
 * every such change applied, in the order they were made. One that failed is simply no longer in
 * the list, and so no longer shown.
 */
export type PendingOp =
  | { op: "create"; node: PageNode; parent: ParentRef; order: PageOrder }
  | { op: "rename"; page: PageId; title: PageTitle }
  | { op: "icon"; page: PageId; icon: Icon | null }
  | { op: "move"; page: PageId; parent: ParentRef; order: PageOrder }
  | { op: "trash"; pages: readonly PageId[] };

/**
 * What a row says about a page until the server has answered: it is being made, it is on its way
 * to another place, or to the trash. A new title or icon is simply shown.
 */
export type PendingKind = "create" | "move" | "trash";

export interface Shown {
  tree: Tree;
  pending: ReadonlyMap<PageId, PendingKind>;
}

/**
 * The row of a page that is being made. Its id is only for this browser, until the server answers
 * with the real page, so it is a page the reader may only look at: it cannot be renamed, moved or
 * written into yet. It has no position: the server makes every one.
 */
export function placeholder(tree: Tree, parent: ParentRef, title: PageTitle): PageNode {
  const id = parseId("PageId", randomUuid());
  if (id === null) throw new Error("no id for a new page");
  const above = parent.in === "page" ? tree.byId.get(parent.page_id) : undefined;
  return {
    id,
    kind: "page",
    space_id: parent.in === "space" ? parent.space_id : (above?.space_id ?? null),
    placement: parent.in === "space" ? { at: "root" } : { at: "child", parent_id: parent.page_id },
    position: null,
    title,
    other_names: [],
    icon: null,
    // Nothing can be done with it before the server has made it.
    level: "view",
    updated_at: timestamp(new Date()),
    edited_by: null,
    // Whether a link above shows it is the server's to say, with the page it makes.
    is_public: false,
  };
}

/** The tree while changes are applied to it: copies of the lists and pages that were touched. */
class Draft {
  readonly tree: Tree;
  readonly nodes = new Map<PageId, PageNode>();
  readonly lists = new Map<string, PageNode[]>();
  readonly pending = new Map<PageId, PendingKind>();

  constructor(tree: Tree) {
    this.tree = tree;
  }

  node(id: PageId): PageNode | undefined {
    return this.nodes.get(id) ?? this.tree.byId.get(id);
  }

  /** The pages in `parent` as they are now, to read. */
  peek(parent: TreeParent): readonly PageNode[] {
    return this.lists.get(parentKey(parent)) ?? this.tree.childrenOf(parent);
  }

  /** The pages in `parent`, to change. */
  list(parent: TreeParent): PageNode[] {
    const key = parentKey(parent);
    let list = this.lists.get(key);
    if (list === undefined) {
      list = [...this.tree.childrenOf(parent)];
      this.lists.set(key, list);
    }
    return list;
  }

  /** Puts the changed `node` where the old one was in its list. */
  replace(node: PageNode): void {
    this.nodes.set(node.id, node);
    const list = this.list(parentOf(node));
    const at = list.findIndex(({ id }) => id === node.id);
    if (at >= 0) list[at] = node;
  }

  remove(node: PageNode): void {
    const list = this.list(parentOf(node));
    const at = list.findIndex(({ id }) => id === node.id);
    if (at >= 0) list.splice(at, 1);
  }

  shown(): Shown {
    const changed = this.nodes.size > 0 || this.lists.size > 0;
    const tree = changed ? withLists(this.tree, [...this.nodes.values()], this.lists) : this.tree;
    return { tree, pending: this.pending };
  }
}

/** Whether `parent` is `page` or below it: nothing can be moved into itself. */
function isWithin(draft: Draft, page: PageId, parent: ParentRef): boolean {
  let above = parent.in === "page" ? draft.node(parent.page_id) : undefined;
  for (let steps = 0; above !== undefined && steps < 1000; steps += 1) {
    if (above.id === page) return true;
    above = above.placement.at === "child" ? draft.node(above.placement.parent_id) : undefined;
  }
  return false;
}

/** Whether there is such a place. A space is taken on trust: the tree holds pages only. */
function exists(draft: Draft, parent: ParentRef): boolean {
  return parent.in === "space" || draft.node(parent.page_id) !== undefined;
}

/** Where `order` puts a page among `siblings`, or `null` when it names a page that is not there. */
function placeAmong(siblings: readonly PageNode[], order: PageOrder): number | null {
  switch (order.to) {
    case "first":
      return 0;
    case "last":
      return siblings.length;
    case "before":
    case "after": {
      const at = siblings.findIndex(({ id }) => id === order.page_id);
      if (at < 0) return null;
      return order.to === "before" ? at : at + 1;
    }
  }
}

/** `node` as it is once it stands in `parent`. Its position is the server's to make. */
function placedIn(draft: Draft, node: PageNode, parent: ParentRef): PageNode {
  if (parent.in === "space")
    return { ...node, placement: { at: "root" }, space_id: parent.space_id };
  const space_id = draft.node(parent.page_id)?.space_id ?? null;
  return { ...node, placement: { at: "child", parent_id: parent.page_id }, space_id };
}

/** Puts `node` into `parent` as `order` says. `false` when there is no such place. */
function insert(draft: Draft, node: PageNode, parent: ParentRef, order: PageOrder): boolean {
  if (!exists(draft, parent) || isWithin(draft, node.id, parent)) return false;
  const others = draft.peek(parent).filter(({ id }) => id !== node.id);
  const at = placeAmong(others, order);
  if (at === null) return false;
  if (draft.node(node.id) !== undefined) draft.remove(node);
  const placed = placedIn(draft, node, parent);
  draft.nodes.set(placed.id, placed);
  draft.list(parent).splice(at, 0, placed);
  return true;
}

function retitle(draft: Draft, node: PageNode, title: PageTitle): void {
  const parent = parentOf(node);
  const renamed = { ...node, title };
  if (parent.in !== "shared") {
    draft.replace(renamed);
    return;
  }
  // What was shared is listed by title.
  draft.remove(node);
  draft.nodes.set(renamed.id, renamed);
  insertInOrder(parent, draft.list(parent), renamed);
}

function apply(draft: Draft, op: PendingOp): void {
  if (op.op === "create") {
    if (insert(draft, op.node, op.parent, op.order)) draft.pending.set(op.node.id, "create");
    return;
  }
  if (op.op === "trash") {
    for (const id of op.pages) if (draft.node(id) !== undefined) draft.pending.set(id, "trash");
    return;
  }
  const node = draft.node(op.page);
  if (node === undefined) return;
  switch (op.op) {
    case "rename": {
      retitle(draft, node, op.title);
      return;
    }
    case "icon": {
      draft.replace({ ...node, icon: op.icon });
      return;
    }
    case "move":
      if (insert(draft, node, op.parent, op.order) && !draft.pending.has(node.id)) {
        draft.pending.set(node.id, "move");
      }
  }
}

/**
 * The tree as it is shown: what the server said, with every change that is still on its way.
 * A change that no longer fits, as a move into a page that has gone meanwhile, is left out.
 */
export function applyPending(tree: Tree, ops: readonly PendingOp[]): Shown {
  const draft = new Draft(tree);
  for (const op of ops) apply(draft, op);
  return draft.shown();
}
