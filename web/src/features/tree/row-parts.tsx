import { ChevronRight, FileText, Globe, Lock, Table2, Users, type LucideIcon } from "lucide-react";
import type { MouseEvent, ReactNode } from "react";

import type { Icon as PageIcon, PageKind } from "@/api/types";
import { cx, Icon, IconButton, type TagColor } from "@/ui";

import { PUBLIC, PUBLIC_MEANS, UNTITLED } from "./names";
import type { GroupRow, Twist } from "./rows";

/**
 * One row of the tree, as the sidebar and the page picker both draw it. A row is as tall as the
 * token `--row-h`, less a hair of air to the next one.
 */
export const treeRow =
  "group/row absolute inset-x-0 flex items-center gap-1.5 rounded-sm pr-1 text-ink-muted select-none hover:bg-hover hover:text-ink data-menu:bg-hover data-menu:text-ink focus-visible:-outline-offset-2 aria-[current=page]:bg-selected aria-[current=page]:font-semibold aria-[current=page]:text-selected-ink aria-busy:opacity-60 aria-disabled:opacity-50";

/** The room before a row's content: the sidebar's edge, and one step for each level it is moved in. */
export const indentOf = (steps: number) => 6 + steps * 16;

export interface TwistyProps {
  twist: Twist;
  onToggle: () => void;
}

/**
 * The arrow that opens and closes a row, for the pointer. The keyboard uses the arrow keys on the
 * row itself, which says whether it is open, so this is hidden from screen readers.
 */
export function Twisty({ twist, onToggle }: TwistyProps) {
  const toggle = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    onToggle();
  };
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-hidden="true"
      // Focus stays on the row.
      onMouseDown={(event) => event.preventDefault()}
      onClick={toggle}
      className={cx(
        "-mx-0.5 grid h-full w-4.5 shrink-0 place-items-center rounded-xs text-ink-faint hover:text-ink",
        twist === "none" && "invisible",
      )}
    >
      <Icon
        icon={ChevronRight}
        size="sm"
        className={cx("transition-transform", twist === "open" && "rotate-90")}
      />
    </button>
  );
}

/** What a page without an emoji is drawn with: a database is a table, and any other page a sheet of paper. */
export const signOf = (kind: PageKind): LucideIcon => (kind === "database" ? Table2 : FileText);

/** The emoji of a page, or the sheet of paper that every page without one gets, and a database its table. */
export function PageGlyph({ icon, kind }: { icon: PageIcon | null; kind: PageKind }) {
  if (icon === null) {
    return (
      <Icon icon={signOf(kind)} className="text-ink-faint in-aria-[current=page]:text-current" />
    );
  }
  return (
    <span
      aria-hidden="true"
      className="grid size-4 shrink-0 place-items-center text-base leading-none"
    >
      {icon}
    </span>
  );
}

/** A title, cut off with an ellipsis at its end, whichever way its script runs. */
export function RowTitle({ title }: { title: string }) {
  return (
    <span
      dir="auto"
      // On the row of the open page it takes that row's ink: the faint one is too pale on its fill.
      className={cx(
        "min-w-0 flex-1 truncate text-left",
        title === "" && "text-ink-faint in-aria-[current=page]:text-current",
      )}
    >
      {title === "" ? UNTITLED : title}
    </span>
  );
}

/**
 * The mark of a page that a public link shows, at the end of its row: a globe, and the word for
 * it where it is read out. The row is named after the page alone, so it is described by that
 * word: give the row `aria-describedby` with the same id.
 */
export function PublicMark({ id }: { id: string }) {
  return (
    <span
      title={PUBLIC_MEANS}
      className="grid size-4 shrink-0 place-items-center text-ink-faint in-aria-[current=page]:text-current"
    >
      <Icon icon={Globe} size="sm" />
      <span id={id} className="sr-only">
        {PUBLIC}
      </span>
    </span>
  );
}

const tiles = {
  blue: "bg-tag-blue-bg text-tag-blue-ink",
  amber: "bg-tag-amber-bg text-tag-amber-ink",
  green: "bg-tag-green-bg text-tag-green-ink",
  rose: "bg-tag-rose-bg text-tag-rose-ink",
  violet: "bg-tag-violet-bg text-tag-violet-ink",
} as const satisfies Partial<Record<TagColor, string>>;
const tileColors = Object.values(tiles);

/** One colour per space, the same on every visit: from its key, not from its place in the list. */
function tileOf(key: string): string {
  let sum = 0;
  for (let at = 0; at < key.length; at += 1) sum += key.charCodeAt(at);
  return tileColors[sum % tileColors.length] ?? tiles.blue;
}

const sectionIcons = { private: Lock, shared: Users } as const satisfies Record<string, LucideIcon>;

/**
 * What stands before the name of a space or a section: its emoji, or a tile with its first
 * letter. The letter is drawn by the style sheet, so that it is no text of the row: the row's
 * name is the space's, and what can be read on it must not say more.
 */
export function GroupGlyph({ row }: { row: GroupRow }) {
  if (row.group !== "team") return <Icon icon={sectionIcons[row.group]} size="xs" />;
  const tile = "grid size-5 shrink-0 place-items-center rounded-xs leading-none";
  if (row.icon !== null) {
    return (
      <span aria-hidden="true" className={cx(tile, "text-base")}>
        {row.icon}
      </span>
    );
  }
  return (
    <span
      aria-hidden="true"
      data-letter={(Array.from(row.name.trim())[0] ?? "").toLocaleUpperCase()}
      className={cx(tile, tileOf(row.key), "text-2xs font-bold before:content-[attr(data-letter)]")}
    />
  );
}

/** The buttons at the end of a row. They show when the row is pointed at, focused, or touched. */
export function RowActions({ children }: { children: ReactNode }) {
  return (
    <span className="hidden shrink-0 items-center group-hover/row:flex group-focus-visible/row:flex group-data-menu/row:flex pointer-coarse:flex">
      {children}
    </span>
  );
}

export interface RowButtonProps {
  icon: LucideIcon;
  label: string;
  onClick: (event: MouseEvent<HTMLElement>) => void;
}

/** A button on a row. Tab passes it by: the row's menu holds the same action for the keyboard. */
export function RowButton({ icon, label, onClick }: RowButtonProps) {
  return (
    <IconButton
      icon={icon}
      label={label}
      size="sm"
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      onClick={(event) => {
        event.stopPropagation();
        // The second click of a double click was meant for the same thing, not for another one.
        if (event.detail <= 1) onClick(event);
      }}
    />
  );
}
