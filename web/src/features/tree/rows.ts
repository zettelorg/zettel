import type { AccessLevel, Icon, PageNode, ParentRef, Space, UserId } from "@/api/types";

import { parentKey, type Tree, type TreeParent } from "./model";
import { canEdit, isOwnSpace, SHARED_WITH_ME, spaceLabel } from "./names";

/**
 * The tree as the sidebar lists it: one row per space and per page that is not inside something
 * closed, top to bottom. Only the rows near the window are ever drawn, so a row is plain data.
 */

/** Whether a row can be opened, and is. `none`: there is nothing in it. */
export type Twist = "open" | "closed" | "none";

/** What stands at the first level: a team space, a private one, or what others shared. */
export type GroupKind = "team" | "private" | "shared";

interface Listed {
  /** One text per row, and what `toggled` holds: the `parentKey` of the row as a parent. */
  key: string;
  twist: Twist;
  /** For `aria-level`, `aria-posinset` and `aria-setsize`. */
  level: number;
  posinset: number;
  setsize: number;
}

/** A heading between rows. It is no item of the tree. */
export interface LabelRow {
  kind: "label";
  key: string;
  text: string;
  /** What stands above other rows, or in the place of rows that are not there yet. */
  is: "heading" | "nothing_yet";
}

export interface GroupRow extends Listed {
  kind: "group";
  group: GroupKind;
  /** What a page is created or dropped in here. */
  self: TreeParent;
  name: string;
  /** The reader's own private space. */
  isOwn: boolean;
  icon: Icon | null;
  /** What the reader may do at the top of it. `null` where nothing can be put. */
  access: AccessLevel | null;
}

export interface PageRow extends Listed {
  kind: "page";
  node: PageNode;
  /** What the page is listed in. */
  parent: TreeParent;
  /** How far the row is moved in, in steps. */
  indent: number;
}

export type Row = LabelRow | GroupRow | PageRow;
/** A row of the tree itself, which focus can be on. */
export type ItemRow = GroupRow | PageRow;

/**
 * What `row` is as a place to put pages into, or `null` when the reader may not: a page they can
 * change, or a space that lets them. What was shared is a heading and no place. The server has
 * the last word; this keeps what it would refuse from being offered.
 */
export function placeIn(row: ItemRow): ParentRef | null {
  if (row.kind === "page") {
    return canEdit[row.node.level] ? { in: "page", page_id: row.node.id } : null;
  }
  return row.self.in === "space" && row.access !== null && canEdit[row.access] ? row.self : null;
}

export interface Sections {
  /** The spaces the reader can open. */
  spaces: readonly Space[];
  me: UserId;
  /** Whether the reader may make spaces: their heading is there before the first one is. */
  makesSpaces?: boolean;
  /** Some pages are not in the tree, because there are too many. */
  isCut?: boolean;
}

const byText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

type Group = Omit<GroupRow, keyof Listed | "kind"> & { key: string };

function spaceGroup(space: Space, me: UserId): Group {
  const self: TreeParent = { in: "space", space_id: space.id };
  return {
    key: parentKey(self),
    group: space.kind.kind,
    self,
    name: spaceLabel(space, me),
    isOwn: isOwnSpace(space, me),
    icon: space.icon,
    access: space.level,
  };
}

const sharedGroup: Group = {
  key: parentKey({ in: "shared" }),
  group: "shared",
  self: { in: "shared" },
  name: SHARED_WITH_ME,
  isOwn: false,
  icon: null,
  access: null,
};

/** Team spaces in their order, then the reader's own private space, then other private ones. */
function groupsOf(tree: Tree, { spaces, me }: Sections): Group[] {
  const team = spaces
    .filter((space) => space.kind.kind === "team")
    .sort((a, b) => byText(a.sort_key, b.sort_key) || byText(a.id, b.id));
  const kept = spaces.filter((space) => space.kind.kind === "private");
  const own = kept.filter((space) => isOwnSpace(space, me));
  const others = kept.filter((space) => !isOwnSpace(space, me));
  const groups = [...team, ...own, ...others].map((space) => spaceGroup(space, me));
  return tree.childrenOf({ in: "shared" }).length > 0 ? [...groups, sharedGroup] : groups;
}

/** Pages are closed until opened, and everything at the first level is open until closed. */
function twistOf(
  kind: ItemRow["kind"],
  key: string,
  filled: boolean,
  toggled: ReadonlySet<string>,
): Twist {
  if (!filled) return "none";
  return toggled.has(key) === (kind === "page") ? "open" : "closed";
}

interface Frame {
  parent: TreeParent;
  pages: readonly PageNode[];
  next: number;
  indent: number;
  level: number;
}

/** Appends the pages of `frame`, and of every open page among them, in the order of the tree. */
function listPages(rows: Row[], tree: Tree, toggled: ReadonlySet<string>, first: Frame): void {
  const stack: Frame[] = [first];
  for (let frame = stack.at(-1); frame !== undefined; frame = stack.at(-1)) {
    const node = frame.pages[frame.next];
    if (node === undefined) {
      stack.pop();
      continue;
    }
    frame.next += 1;
    const self: TreeParent = { in: "page", page_id: node.id };
    const key = parentKey(self);
    const pages = tree.childrenOf(self);
    const twist = twistOf("page", key, pages.length > 0, toggled);
    rows.push({
      kind: "page",
      key,
      node,
      parent: frame.parent,
      twist,
      indent: frame.indent,
      level: frame.level,
      posinset: frame.next,
      setsize: frame.pages.length,
    });
    if (twist === "open") {
      stack.push({
        parent: self,
        pages,
        next: 0,
        indent: frame.indent + 1,
        level: frame.level + 1,
      });
    }
  }
}

/**
 * The rows of the sidebar. `toggled` holds the keys of the rows that are not in their usual state:
 * the pages that are open, and the spaces and sections that are closed.
 */
export function flatten(tree: Tree, sections: Sections, toggled: ReadonlySet<string>): Row[] {
  const rows: Row[] = [];
  const groups = groupsOf(tree, sections);
  if (sections.makesSpaces === true || groups.some(({ group }) => group === "team")) {
    rows.push({ kind: "label", key: "label:spaces", text: "Spaces", is: "heading" });
  }
  groups.forEach((group, index) => {
    const pages = tree.childrenOf(group.self);
    const twist = twistOf("group", group.key, pages.length > 0, toggled);
    rows.push({
      kind: "group",
      ...group,
      twist,
      level: 1,
      posinset: index + 1,
      setsize: groups.length,
    });
    // Under its heading alone nobody new would know what it is for.
    if (group.isOwn && twist === "none" && sections.isCut !== true) {
      const text = "No pages yet. Only you see them.";
      rows.push({ kind: "label", key: "label:private", text, is: "nothing_yet" });
    }
    if (twist !== "open") return;
    // The pages of a team space stand below its name, moved in. Private and shared pages stand
    // below a heading, at the edge.
    const indent = group.group === "team" ? 1 : 0;
    listPages(rows, tree, toggled, { parent: group.self, pages, next: 0, indent, level: 2 });
  });
  return rows;
}

/** Where each row of the tree is in the list, by key. Headings are left out. */
export function indexRows(rows: readonly Row[]): ReadonlyMap<string, number> {
  const index = new Map<string, number>();
  rows.forEach((row, at) => {
    if (row.kind !== "label") index.set(row.key, at);
  });
  return index;
}
