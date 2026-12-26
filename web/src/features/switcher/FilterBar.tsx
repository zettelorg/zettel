import { CalendarDays, CornerDownRight, LayoutGrid, Tag, Type, UserRound, X } from "lucide-react";
import type { MouseEvent } from "react";

import type { PageId } from "@/api/types";
import { chips as make, type Chip, type Named, type PickerKind } from "@/features/search";
import { Icon } from "@/ui";

/** The filters that begin with a list to choose from, in the order their buttons stand. */
const pickers = [
  { kind: "in", label: "In a page", icon: CornerDownRight },
  { kind: "space", label: "Space", icon: LayoutGrid },
  { kind: "tag", label: "Tag", icon: Tag },
  { kind: "by", label: "Made by", icon: UserRound },
  { kind: "edited", label: "Edited", icon: CalendarDays },
  { kind: "created", label: "Created", icon: CalendarDays },
] as const satisfies readonly { kind: PickerKind; label: string; icon: typeof Tag }[];

const add =
  "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-sm whitespace-nowrap text-ink-muted hover:bg-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-text pointer-coarse:h-9";

/** A press leaves the focus in the box: whoever presses a filter goes on typing. */
const stay = (event: MouseEvent) => {
  event.preventDefault();
};

export interface FilterBarProps {
  chips: readonly Chip[];
  /** The page that is open, when it has pages below it: the first filter on offer. */
  here: Named<PageId> | null;
  onAdd: (chip: Chip) => void;
  onRemove: (key: string) => void;
  /** Begins a filter that is chosen from a list. */
  onStart: (kind: PickerKind) => void;
}

/**
 * The filters of a search, under its box: those that are chosen, each with a way to take it back,
 * and a button for each kind there is. A button does what writing the filter's name does, and
 * shows it in the box, so that the names are learnt by pressing.
 */
export function FilterBar({ chips, here, onAdd, onRemove, onStart }: FilterBarProps) {
  const chosen = new Set(chips.map(({ key }) => key));
  const below = here === null ? null : make.below(here);
  const titles = make.titleOnly();
  return (
    <div
      role="group"
      aria-label="Filters"
      // As wide as the palette and no wider. Where they do not fit in one line they take two:
      // a filter that lies beyond the edge is one that nobody finds.
      className="flex w-0 min-w-full shrink-0 flex-wrap items-center gap-1 border-b border-line px-2.5 py-1.5"
    >
      {chips.map(({ key, label }) => (
        <span
          key={key}
          className="inline-flex h-7 shrink-0 items-center gap-0.5 rounded-full bg-accent-soft ps-2.5 pe-1 text-sm font-medium whitespace-nowrap text-accent-text pointer-coarse:h-9"
        >
          <span dir="auto">{label}</span>
          <button
            type="button"
            aria-label={`Remove filter: ${label}`}
            className="grid size-5 place-items-center rounded-full hover:bg-pressed focus-visible:outline-2 focus-visible:outline-accent-text pointer-coarse:size-8"
            onMouseDown={stay}
            onClick={() => onRemove(key)}
          >
            <Icon icon={X} size="sm" />
          </button>
        </span>
      ))}
      {below !== null && !chosen.has(below.key) && (
        <button type="button" className={add} onMouseDown={stay} onClick={() => onAdd(below)}>
          <Icon icon={CornerDownRight} size="sm" />
          Below this page
        </button>
      )}
      {pickers.map(({ kind, label, icon }) => (
        <button
          key={kind}
          type="button"
          // Named with what it is, for whoever hears the buttons one by one.
          aria-label={`${label} filter`}
          className={add}
          onMouseDown={stay}
          onClick={() => onStart(kind)}
        >
          <Icon icon={icon} size="sm" />
          {label}
        </button>
      ))}
      {!chosen.has(titles.key) && (
        <button type="button" className={add} onMouseDown={stay} onClick={() => onAdd(titles)}>
          <Icon icon={Type} size="sm" />
          Titles only
        </button>
      )}
    </div>
  );
}
