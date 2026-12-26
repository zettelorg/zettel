import { useMemo, useState } from "react";

import type { PageId, ParentRef } from "@/api/types";
import { useMe } from "@/app/session";
import { cx } from "@/ui";

import type { RowList } from "./drop-target";
import { patchTree, subtreeOf } from "./model";
import { canEdit, UNTITLED } from "./names";
import { useSpaces } from "./places";
import { GroupGlyph, indentOf, PageGlyph, RowTitle, treeRow, Twisty } from "./row-parts";
import { flatten, indexRows, type ItemRow, type Row } from "./rows";
import { useTreeView } from "./tree";
import { itemProps, TreeList, type RowSlot } from "./TreeList";
import { TreeStatus } from "./TreeStatus";

export interface PagePickerProps {
  /** The person chose where a page is to go: the top of a space, or another page. */
  onPick: (parent: ParentRef) => void;
  /** A page that cannot be chosen, with everything below it: the one that is being moved. */
  exclude: PageId | null;
}

/** What `row` is as a destination, if the reader may put pages there. */
function placeOf(row: ItemRow): ParentRef | null {
  if (row.kind === "page") {
    return canEdit[row.node.level] ? { in: "page", page_id: row.node.id } : null;
  }
  return row.self.in === "space" && row.access !== null && canEdit[row.access] ? row.self : null;
}

interface PickRowProps {
  row: ItemRow;
  slot: RowSlot;
  onToggle: (key: string) => void;
}

function PickRow({ row, slot, onToggle }: PickRowProps) {
  const place = placeOf(row);
  const indent = row.kind === "page" ? row.indent : 0;
  const name = row.kind === "page" ? row.node.title || UNTITLED : row.name;
  return (
    <div
      {...itemProps(row, { ...slot, style: { ...slot.style, paddingLeft: indentOf(indent) } })}
      aria-label={name}
      aria-disabled={place === null || undefined}
      className={cx(treeRow, place !== null && "cursor-pointer")}
    >
      <Twisty twist={row.twist} onToggle={() => onToggle(row.key)} />
      {row.kind === "page" ? <PageGlyph icon={row.node.icon} /> : <GroupGlyph row={row} />}
      <RowTitle title={row.kind === "page" ? row.node.title : row.name} />
    </div>
  );
}

/**
 * The spaces and pages of the workspace, to choose one that a page goes into. It is the tree of
 * the sidebar again, with the same keys: arrows to move and to open, Enter to choose. Where the
 * reader may not put pages, the row is there to be opened and cannot be chosen.
 */
export function PagePicker({ onPick, exclude }: PagePickerProps) {
  const view = useTreeView();
  const spaces = useSpaces();
  const me = useMe().user_id;
  const [toggled, setToggled] = useState<ReadonlySet<string>>(new Set());
  const [focused, setFocused] = useState<string | null>(null);

  const list = useMemo<RowList>(() => {
    // Without the page that is moved and what is below it: a page cannot go into itself.
    const tree =
      exclude === null ? view.tree : patchTree(view.tree, [], subtreeOf(view.tree, exclude));
    const rows = flatten(tree, { spaces: spaces ?? [], me }, toggled).filter(
      (row) => row.kind !== "label",
    );
    return { tree, rows, index: indexRows(rows) };
  }, [view.tree, spaces, me, toggled, exclude]);

  const toggle = (key: string) => {
    setToggled((now) => {
      const next = new Set(now);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  };

  if (!view.loaded || spaces === undefined)
    return <TreeStatus failed={view.failed} onRetry={() => undefined} />;
  return (
    <TreeList
      label="Where to"
      list={list}
      focused={focused}
      onFocus={setFocused}
      onToggle={toggle}
      onIntent={(intent) => {
        const place = intent.do === "activate" ? placeOf(intent.row) : null;
        if (place !== null) onPick(place);
      }}
      className="h-[calc(var(--row-h)*9)] flex-none rounded-md bg-sunken px-1"
    >
      {(row: Row, slot: RowSlot) =>
        row.kind === "label" ? null : (
          <PickRow key={row.key} row={row} slot={slot} onToggle={toggle} />
        )
      }
    </TreeList>
  );
}
