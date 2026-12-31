import {
  ArrowDown,
  ArrowUp,
  Copy,
  CornerUpRight,
  ExternalLink,
  Link2,
  PencilLine,
  Plus,
  Table2,
  Trash2,
  UsersRound,
  X,
} from "lucide-react";

import { hasTabs } from "@/lib/desktop";
import { MenuItem, MenuNote, MenuSeparator } from "@/ui";

import type { Step } from "./drop-target";
import { canEdit, countedPages } from "./names";
import { placeIn, type ItemRow, type PageRow } from "./rows";

/** What the menu of a row can ask for. */
export interface MenuEvents {
  openInTab: (row: PageRow) => void;
  copyLink: (row: PageRow) => void;
  share: (row: PageRow) => void;
  add: (row: ItemRow) => void;
  addDatabase: (row: ItemRow) => void;
  rename: (row: PageRow) => void;
  duplicate: (row: PageRow) => void;
  moveTo: (rows: readonly PageRow[]) => void;
  step: (row: PageRow, step: Step) => void;
  trash: (row: PageRow) => void;
  /** `keys` are those of all rows that go, also of the selected ones below another one of them. */
  trashAll: (rows: readonly PageRow[], keys: ReadonlySet<string>) => void;
  /** Selects nothing any more. */
  letGo: () => void;
}

/** Whether a row has a menu at all: a page always, a space when pages can be put into it. */
export function hasMenu(row: ItemRow): boolean {
  return row.kind === "page" || placeIn(row) !== null;
}

function PageItems({ row, on }: { row: PageRow; on: MenuEvents }) {
  return (
    <>
      <MenuItem icon={Plus} onClick={() => on.add(row)}>
        {row.node.kind === "database" ? "New row" : "New page inside"}
      </MenuItem>
      {/* What is in a database is one of its rows. */}
      {row.node.kind === "page" && (
        <MenuItem icon={Table2} onClick={() => on.addDatabase(row)}>
          New database inside
        </MenuItem>
      )}
      <MenuItem
        icon={PencilLine}
        shortcut="F2"
        aria-keyshortcuts="F2"
        onClick={() => on.rename(row)}
      >
        Rename
      </MenuItem>
      <MenuItem icon={Copy} onClick={() => on.duplicate(row)}>
        Duplicate
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={CornerUpRight} onClick={() => on.moveTo([row])}>
        Move to…
      </MenuItem>
      <MenuItem
        icon={ArrowUp}
        shortcut="Alt ↑"
        aria-keyshortcuts="Alt+ArrowUp"
        onClick={() => on.step(row, "up")}
      >
        Move up
      </MenuItem>
      <MenuItem
        icon={ArrowDown}
        shortcut="Alt ↓"
        aria-keyshortcuts="Alt+ArrowDown"
        onClick={() => on.step(row, "down")}
      >
        Move down
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={Trash2} tone="danger" onClick={() => on.trash(row)}>
        Move to trash
      </MenuItem>
    </>
  );
}

export interface SeveralMenuProps {
  /** The keys of the rows that are selected. */
  keys: ReadonlySet<string>;
  /** The pages that go, with whatever is below them. */
  rows: readonly PageRow[];
  on: MenuEvents;
}

/** What can be done with all the pages that are selected, for the menu of any of them. */
export function SeveralMenu({ keys, rows, on }: SeveralMenuProps) {
  return (
    <>
      <MenuItem icon={CornerUpRight} onClick={() => on.moveTo(rows)}>
        Move {countedPages(keys.size)} to…
      </MenuItem>
      <MenuItem icon={Trash2} tone="danger" onClick={() => on.trashAll(rows, keys)}>
        Move {countedPages(keys.size)} to trash
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={X} shortcut="Esc" aria-keyshortcuts="Escape" onClick={on.letGo}>
        Clear selection
      </MenuItem>
    </>
  );
}

/** One menu serves every row, so there is one of it at a time. */
const PRIVATE_NOTE = "private-means";

export interface RowMenuProps {
  row: ItemRow | null;
  on: MenuEvents;
  /** Whether the reader may see who a page is shared with: everyone but a guest. */
  sharing: boolean;
  /** Asks for a new space, for whoever may make one. */
  newSpace: (() => void) | null;
}

/**
 * What can be done with a row, for the right mouse button, a long press, Shift+F10 and the
 * button on the row. A reader who may not change the page still gets its link, and who it is
 * shared with.
 */
export function RowMenu({ row, on, sharing, newSpace }: RowMenuProps) {
  // The menu was open when somebody took the page away: nothing in it would still work.
  if (row === null) return <MenuItem disabled>This page is no longer there</MenuItem>;
  if (row.kind === "group") {
    return (
      <>
        {row.isOwn && (
          <MenuNote>
            <span id={PRIVATE_NOTE} className="block max-w-56 text-pretty whitespace-normal">
              For your own pages. Nobody else can open them, unless you share one.
            </span>
          </MenuNote>
        )}
        {/* Words in a menu are not read out by themselves: they are read with what can be chosen. */}
        <MenuItem
          icon={Plus}
          aria-describedby={row.isOwn ? PRIVATE_NOTE : undefined}
          onClick={() => on.add(row)}
        >
          New page
        </MenuItem>
        <MenuItem icon={Table2} onClick={() => on.addDatabase(row)}>
          New database
        </MenuItem>
        {row.group === "team" && newSpace !== null && (
          <MenuItem icon={Plus} onClick={newSpace}>
            New space…
          </MenuItem>
        )}
      </>
    );
  }
  return (
    <>
      <MenuItem icon={ExternalLink} onClick={() => on.openInTab(row)}>
        {hasTabs() ? "Open in new tab" : "Open"}
      </MenuItem>
      <MenuItem icon={Link2} onClick={() => on.copyLink(row)}>
        Copy link
      </MenuItem>
      {sharing && (
        <MenuItem icon={UsersRound} onClick={() => on.share(row)}>
          Share…
        </MenuItem>
      )}
      {canEdit[row.node.level] && (
        <>
          <MenuSeparator />
          <PageItems row={row} on={on} />
        </>
      )}
    </>
  );
}
