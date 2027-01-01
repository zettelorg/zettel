import { useEffect, useRef, type KeyboardEvent } from "react";

import type { GroupKey, Icon as PageIcon, PageId, Property, PropertyValue } from "@/api/types";
import { TITLE, ValueView, valueText } from "@/features/properties";
import { cx } from "@/ui";

import { focusShown } from "@/lib/focus";
import { useShown } from "../context";
import { type ArrowKey, arrowOf } from "./moving";
import type { Carrying } from "./use-carrying";

export interface CardProps {
  id: PageId;
  set: GroupKey;
  /** What a card says below its name: the columns of the view, but for the one that the board goes by. */
  columns: readonly Property[];
  mayMove: boolean;
  isTabStop: boolean;
  carrying: Carrying;
  onFocus: () => void;
  /** An arrow, while no card is carried: to the next card in that direction. */
  onArrow: (key: ArrowKey) => void;
}

function Name({ icon, title }: { icon: PageIcon | null; title: string }) {
  return (
    <span className={cx("font-medium wrap-anywhere", title === "" && "text-ink-faint")}>
      {icon !== null && <span aria-hidden="true">{icon} </span>}
      <bdi>{title || "Untitled"}</bdi>
    </span>
  );
}

/** What a card says of one column. It says nothing of one without a value, and of a box that is not ticked. */
function Line({ column, value }: { column: Property; value: PropertyValue | null }) {
  if (value === null || (value.kind === "checkbox" && !value.ticked)) return null;
  return (
    <span className="flex min-w-0 items-center gap-2 text-xs text-ink-muted">
      {/* A number alone says nothing. What else there is, is known by its looks. */}
      <span className={value.kind === "number" ? "shrink-0" : "sr-only"}>{column.name}</span>
      <span className="line-clamp-2 min-w-0">
        <ValueView value={value} isPlain />
      </span>
      {value.kind === "checkbox" && <span aria-hidden="true">{column.name}</span>}
    </span>
  );
}

/** A row as a card. */
export function Card({
  id,
  set,
  columns,
  mayMove,
  isTabStop,
  carrying,
  onFocus,
  onArrow,
}: CardProps) {
  const { rows, onOpen } = useShown();
  const { attachCard, now, onKeyDown } = carrying;
  const box = useRef<HTMLButtonElement>(null);
  const row = rows.rowOf(id);
  const title = valueText(rows.valueOf(id, TITLE));
  const isCarried = now?.id === id && (now.by === "keys" ? now.to.set : now.from) === set;
  useEffect(() => {
    if (box.current === null || !mayMove) return undefined;
    return attachCard(box.current, set, id);
  }, [attachCard, mayMove, set, id]);
  // The card that is carried with the keys is drawn in another column then, and keeps the keyboard.
  const isHeld = isCarried && now.by === "keys";
  useEffect(() => {
    if (isHeld) focusShown(box.current);
  }, [isHeld, now?.to.set, now?.to.at]);
  const keys = (event: KeyboardEvent) => {
    if (mayMove) onKeyDown(event, id, set);
    const arrow = arrowOf(event.key);
    if (event.defaultPrevented || arrow === undefined) return;
    event.preventDefault();
    onArrow(arrow);
  };
  return (
    <button
      ref={box}
      type="button"
      data-card={id}
      tabIndex={isTabStop ? 0 : -1}
      aria-describedby={mayMove ? "board-how" : undefined}
      aria-pressed={isHeld || undefined}
      onFocus={onFocus}
      onKeyDown={keys}
      onClick={() => {
        if (now === null) onOpen(id);
      }}
      data-carried={isCarried ? now.by : undefined}
      className="db-card"
    >
      <Name icon={row?.icon ?? null} title={title} />
      {columns.map((column) => (
        <Line key={column.id} column={column} value={rows.valueOf(id, column.id)} />
      ))}
    </button>
  );
}
