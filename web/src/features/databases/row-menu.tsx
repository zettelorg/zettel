import {
  ArrowDown,
  ArrowDownToLine,
  ArrowDownUp,
  ArrowUp,
  ArrowUpToLine,
  Ellipsis,
  PanelRightOpen,
  Rows3,
  Trash2,
} from "lucide-react";

import { errorMessage } from "@/api/errors";
import { LOOK_FIRST, UNKNOWN } from "@/api/outcome";
import type { GroupKey, PageId } from "@/api/types";
import { isApple } from "@/lib/platform";
import { cx, IconButton, Menu, MenuItem, MenuNote, MenuSub, showToast } from "@/ui";

import type { Desk } from "./desk";
import type { Undone } from "./history";

/** Puts rows in the trash and says so, with the way back. */
function trash(desk: Desk, ids: readonly PageId[], title: string): void {
  const what = ids.length === 1 ? `“${title}”` : `${ids.length} rows`;
  const verb = ids.length === 1 ? "is" : "are";
  const failed = (now: string) => (error: unknown) =>
    void showToast({ title: `${what} ${now}`, description: errorMessage(error), tone: "danger" });
  const goBack = async (undo: () => Promise<Undone>) => {
    const undone = await undo();
    switch (undone.is) {
      case "done":
        return;
      case "nothing":
        // It was taken back in another way since, and can have been done once more after that.
        showToast({
          title: `${what} ${ids.length === 1 ? "was" : "were"} brought back already`,
          description: "What is not in the table is in the trash.",
        });
        return;
      case "lost":
        showToast({ title: UNKNOWN, description: LOOK_FIRST, tone: "danger" });
        return;
      case "partly":
      case "failed":
        failed(`${verb} still in the trash`)(undone.error);
    }
  };
  desk.trash(ids).then(
    (undo) => {
      if (undo === null) return;
      showToast({
        title: `${what} ${verb} in the trash`,
        tone: "success",
        action: {
          label: "Undo",
          onClick: () => void goBack(undo),
        },
      });
    },
    failed(ids.length === 1 ? "was not moved to the trash" : "were not moved to the trash"),
  );
}

/** How a row gets to another place without being dragged: with the keys, a finger or a screen reader. */
export interface RowMoves {
  inOrder:
    | { by: (by: 1 | -1) => void; toEnd: (end: "start" | "end") => void }
    /** Something else makes the order. Without that, for the person alone, a row has a place of its own. */
    | { sortedBy: string; unsort: () => void };
  /** The other groups. */
  groups: readonly { key: GroupKey; name: string }[];
  intoGroup: (group: GroupKey) => void;
}

function Moving({ moves: { inOrder, groups, intoGroup }, alt }: { moves: RowMoves; alt: string }) {
  return (
    <>
      {"by" in inOrder ? (
        <>
          <MenuItem icon={ArrowUp} shortcut={`${alt} ↑`} onClick={() => inOrder.by(-1)}>
            Move up
          </MenuItem>
          <MenuItem icon={ArrowDown} shortcut={`${alt} ↓`} onClick={() => inOrder.by(1)}>
            Move down
          </MenuItem>
          <MenuItem icon={ArrowUpToLine} onClick={() => inOrder.toEnd("start")}>
            Move to the top
          </MenuItem>
          <MenuItem icon={ArrowDownToLine} onClick={() => inOrder.toEnd("end")}>
            Move to the bottom
          </MenuItem>
        </>
      ) : (
        <>
          <MenuNote>
            Sorted by {inOrder.sortedBy}: a row
            <br />
            has no place of its own.
          </MenuNote>
          <MenuItem icon={ArrowDownUp} onClick={inOrder.unsort}>
            Remove the sorting
          </MenuItem>
        </>
      )}
      {groups.length > 0 && (
        <MenuSub icon={Rows3} label="Move to group">
          {groups.map(({ key, name }) => (
            <MenuItem key={key} onClick={() => intoGroup(key)}>
              {name}
            </MenuItem>
          ))}
        </MenuSub>
      )}
    </>
  );
}

export interface RowMenuProps {
  desk: Desk;
  id: PageId;
  title: string;
  editable: boolean;
  /** Rows that are marked together with this one: what can be done with several is done with all of them. */
  marked?: readonly PageId[];
  /** `null` or left out: it is open already. */
  onOpen?: () => void;
  /** The ways to another place. Left out where there is no list around it. */
  moves?: RowMoves | undefined;
  /** The menu is closed: the button is none of the places that the arrows go to. */
  onBack?: () => void;
  /** It is no longer there. */
  onGone?: () => void;
  /** Whether it is in sight before somebody points at the row. */
  isQuiet?: boolean;
}

/** What can be done with a row as a whole, wherever it is shown. */
export function RowMenu(props: RowMenuProps) {
  const { desk, id, title, editable, marked = [], onOpen, moves, onBack, onGone } = props;
  const ids = marked.length > 1 && marked.includes(id) ? marked : [id];
  const [ctrl, alt] = isApple() ? ["⌘", "⌥"] : ["Ctrl", "Alt"];
  return (
    <Menu
      align="end"
      onOpenChange={(open) => {
        if (!open && onBack !== undefined) requestAnimationFrame(onBack);
      }}
      trigger={
        <IconButton
          icon={Ellipsis}
          size="sm"
          tabIndex={props.isQuiet === true ? -1 : undefined}
          data-row-menu
          label={`Actions for ${title}`}
          // A press on the button is none on what it lies on.
          onPointerUp={(event) => event.stopPropagation()}
          className={cx(props.isQuiet === true && "db-offer bg-canvas")}
        />
      }
    >
      {onOpen !== undefined && (
        <MenuItem icon={PanelRightOpen} shortcut={`${ctrl} ↵`} onClick={onOpen}>
          Open
        </MenuItem>
      )}
      {editable && moves !== undefined && <Moving moves={moves} alt={alt} />}
      {editable && (
        <MenuItem
          icon={Trash2}
          tone="danger"
          onClick={() => {
            trash(desk, ids, title);
            onGone?.();
          }}
        >
          {ids.length === 1 ? "Move to trash" : `Move ${ids.length} rows to trash`}
        </MenuItem>
      )}
    </Menu>
  );
}
