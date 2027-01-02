import { Plus } from "lucide-react";
import { useMemo, useState } from "react";

import type { PageId, ParentRef } from "@/api/types";
import { makesSpaces, whoMakesSpaces } from "@/api/spaces";
import { useMe, useWorkspace } from "@/app/session";
import { later } from "@/lib/later";
import { Button, cx, Icon, NoDialog } from "@/ui";

import type { RowList } from "./drop-target";
import { patchTree, subtreesOf } from "./model";
import { UNTITLED } from "./names";
import { useSpaces } from "./places";
import { GroupGlyph, indentOf, PageGlyph, RowTitle, treeRow, Twisty } from "./row-parts";
import { flatten, indexRows, placeIn, type ItemRow, type Row } from "./rows";
import { useTreeView } from "./tree";
import { itemProps, TreeList, type RowSlot } from "./TreeList";
import { TreeStatus } from "./TreeStatus";

// Another feature's, and that one reads this one: fetched when somebody first asks for it.
const useSpaceCode = later(() => import("@/features/spaces"));

function NewSpaceDialog({ onClose }: { onClose: () => void }) {
  const code = useSpaceCode();
  if (code.is === "here") return <code.parts.NewSpaceDialog onClose={onClose} />;
  return code.is === "lost" ? <NoDialog what="The form for a space" onClose={onClose} /> : null;
}

/** Below the places, for whoever misses one. The dialog is above the one that this is in, which stays. */
function AnotherSpace() {
  const { name, role } = useWorkspace();
  const [making, setMaking] = useState(false);
  if (role === "guest") return null;
  if (!makesSpaces[role])
    return <p className="text-sm wrap-anywhere text-ink-muted">{whoMakesSpaces(name)}</p>;
  return (
    <div>
      <Button
        variant="ghost"
        size="sm"
        iconStart={<Icon icon={Plus} />}
        onClick={() => setMaking(true)}
      >
        New space…
      </Button>
      {making && <NewSpaceDialog onClose={() => setMaking(false)} />}
    </div>
  );
}

export interface PagePickerProps {
  /** The person chose where a page is to go: the top of a space, or another page. */
  onPick: (parent: ParentRef) => void;
  /** Pages that cannot be chosen, with everything below them: those that are being moved. */
  exclude: readonly PageId[];
}

interface PickRowProps {
  row: ItemRow;
  slot: RowSlot;
  onToggle: (key: string) => void;
}

function PickRow({ row, slot, onToggle }: PickRowProps) {
  const place = placeIn(row);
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
      {row.kind === "page" ? (
        <PageGlyph icon={row.node.icon} kind={row.node.kind} />
      ) : (
        <GroupGlyph row={row} />
      )}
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
    // Without the pages that are moved and what is below them: a page cannot go into itself.
    const without = subtreesOf(view.tree, exclude);
    const tree = without.length === 0 ? view.tree : patchTree(view.tree, [], without);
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
    <div className="flex flex-col gap-2">
      <TreeList
        label="Where to"
        list={list}
        focused={focused}
        onFocus={setFocused}
        onToggle={toggle}
        onIntent={(intent) => {
          const place = intent.do === "activate" ? placeIn(intent.row) : null;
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
      <AnotherSpace />
    </div>
  );
}
