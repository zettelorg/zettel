import { ArrowDown, ArrowUp, Ellipsis, StarOff } from "lucide-react";
import { useId, type KeyboardEvent } from "react";

import type { Favorite, PageNode, PageOrder } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { Failures } from "@/features/changes";
import { PageGlyph, pageRef, RowTitle, UNTITLED, useTree } from "@/features/tree";
import { cx, IconButton, Menu, MenuItem, sidebarRow } from "@/ui";

import { orderAt, useFavouriteChange } from "./favourites";
import { PageLink } from "./page-link";
import { useFavourites } from "./personal";
import { useReorder, type DropPlace } from "./use-reorder";

interface Listed {
  favourite: Favorite;
  page: PageNode;
}

interface RowProps {
  listed: Listed;
  /** Its place among the favourites that are shown, from 0, and how many there are. */
  at: number;
  count: number;
  /** A dragged favourite would land above or below this one. */
  mark: DropPlace["edge"] | null;
  rowRef: (row: HTMLElement | null) => (() => void) | undefined;
  onMove: (to: number) => void;
  onRemove: () => void;
}

/** A line where a dragged favourite would land. */
const marks = {
  before:
    "before:absolute before:inset-x-1 before:-top-px before:h-0.5 before:rounded-full before:bg-accent",
  after:
    "after:absolute after:inset-x-1 after:-bottom-px after:h-0.5 after:rounded-full after:bg-accent",
} as const satisfies Record<DropPlace["edge"], string>;

function Row({ listed: { page }, at, count, mark, rowRef, onMove, onRemove }: RowProps) {
  const { slug } = useWorkspace();
  const name = page.title === "" ? UNTITLED : page.title;
  // Alt and an arrow move the row, as they move a page in the tree.
  const keyDown = (event: KeyboardEvent) => {
    if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;
    event.preventDefault();
    onMove(event.key === "ArrowUp" ? at - 1 : at + 1);
  };
  return (
    <li ref={rowRef} className={cx("group/fav relative flex items-center", mark && marks[mark])}>
      <PageLink
        to="/w/$slug/p/$pageRef"
        params={{ slug, pageRef: pageRef(page) }}
        draggable={false}
        onKeyDown={keyDown}
        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
        className={cx(sidebarRow, "pr-7")}
      >
        <PageGlyph icon={page.icon} kind={page.kind} />
        <RowTitle title={page.title} />
      </PageLink>
      <span className="absolute right-0.5 hidden group-focus-within/fav:block group-hover/fav:block has-data-popup-open:block pointer-coarse:block">
        <Menu
          trigger={<IconButton icon={Ellipsis} label={`More for ${name}`} size="sm" />}
          align="start"
        >
          <MenuItem icon={ArrowUp} disabled={at === 0} onClick={() => onMove(at - 1)}>
            Move up
          </MenuItem>
          <MenuItem icon={ArrowDown} disabled={at === count - 1} onClick={() => onMove(at + 1)}>
            Move down
          </MenuItem>
          <MenuItem icon={StarOff} onClick={onRemove}>
            Remove from favourites
          </MenuItem>
        </Menu>
      </span>
    </li>
  );
}

/** The favourites the reader can still open, in their order. */
function useListed(): Listed[] {
  const state = useTree();
  const { list } = useFavourites();
  if (state.status !== "ready" || list === undefined) return [];
  return list.flatMap((favourite) => {
    const page = state.tree.byId.get(favourite.page_id);
    return page === undefined ? [] : [{ favourite, page }];
  });
}

function Favourites() {
  const heading = useId();
  const listed = useListed();
  const change = useFavouriteChange();
  const shown = listed.map(({ favourite }) => favourite);
  const move = (page: PageNode, order: PageOrder | null) => {
    if (order !== null) change.mutate({ change: "move", page, order });
  };
  const { rowRef, place } = useReorder((dragged, { key, edge }) => {
    const [from, over] = [dragged, key].map((id) => listed.find(({ page }) => page.id === id));
    if (from !== undefined && over !== undefined) {
      move(from.page, { to: edge, page_id: over.page.id });
    }
  });
  if (listed.length === 0) return null;
  return (
    <section aria-labelledby={heading} className="mt-2 flex min-h-0 flex-col">
      <h2 id={heading} className="px-2 pb-1.5 text-xs font-semibold text-ink-faint">
        Favourites
      </h2>
      <Failures of={change.failures} />
      <ul className="flex max-h-[30vh] flex-col gap-px overflow-y-auto">
        {listed.map((one, at) => (
          <Row
            key={one.page.id}
            listed={one}
            at={at}
            count={listed.length}
            mark={place?.key === one.page.id ? place.edge : null}
            rowRef={rowRef(one.page.id)}
            onMove={(to) => move(one.page, orderAt(shown, one.page.id, to))}
            onRemove={() => change.mutate({ change: "remove", page: one.page })}
          />
        ))}
      </ul>
    </section>
  );
}

/**
 * The person's favourites in the sidebar, between its links and the tree. They are moved by
 * dragging, with Alt and an arrow, or from the menu of a row. Without favourites it is not there.
 */
export function FavouritesSection() {
  return (
    <SidebarSlot place="actions">
      <Favourites />
    </SidebarSlot>
  );
}
