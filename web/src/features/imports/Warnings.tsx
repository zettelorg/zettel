import { ChevronRight } from "lucide-react";
import { useId, useState } from "react";

import type { ImportId, WarningTotal } from "@/api/types";
import { cx, Icon, VisuallyHidden } from "@/ui";

import { Items } from "./Items";
import { counted, many } from "./numbers";
import { Part } from "./parts";
import { shownWarnings, type WarningLine } from "./report-math";

/** What a line says: what it is, how often, and in how many notes. */
function Said({ line: { what, count, notes } }: { line: WarningLine }) {
  return (
    <>
      <span className="min-w-0 grow text-base text-pretty">{what}</span>
      <span className="shrink-0 text-end font-medium tabular-nums">
        {counted(count)}
        <span aria-hidden="true">×</span>
        <VisuallyHidden> times</VisuallyHidden>
        {/* The same number twice says nothing, and what is about no note has none. */}
        {notes > 0 && notes !== count && (
          <span className="block text-sm font-normal text-ink-muted">
            in {many(notes, "note", "notes")}
          </span>
        )}
      </span>
    </>
  );
}

/** A line that opens to the notes that it is about. They are asked for when it does. */
function Line({ of, line }: { of: ImportId; line: WarningLine }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const { warning, what } = line;
  return (
    <>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen((was) => !was)}
        className="flex w-full items-baseline gap-2 rounded-xs py-2 text-start hover:bg-hover"
      >
        <Icon
          icon={ChevronRight}
          className={cx("shrink-0 self-center transition-transform", open && "rotate-90")}
        />
        <Said line={line} />
      </button>
      <div id={id} className="flex flex-col gap-3 ps-6 pb-3 empty:hidden">
        {open && <Items of={of} which={{ warning }} label={`Notes that this is about: ${what}`} />}
      </div>
    </>
  );
}

export interface WarningsProps {
  /** An import of the reader's own: of one of somebody else the notes are not theirs to see. */
  of: ImportId;
  warnings: readonly WarningTotal[];
  /** Before the import: "will", after it: "does". */
  title: string;
}

/**
 * What differs from the original, in words, under what it means for the pages: from pages that
 * are empty down to what only looks different. Each line says how often it happens, and opens to
 * the notes in which it does.
 */
export function Warnings({ of, warnings, title }: WarningsProps) {
  const groups = shownWarnings(warnings);
  if (groups.length === 0) return null;
  return (
    <Part title={title}>
      <div className="flex max-w-[36rem] flex-col gap-4">
        {groups.map(({ title: group, lines }) => (
          <div key={group}>
            <h4 className="text-sm font-medium text-ink-muted">{group}</h4>
            <ul className="mt-1 divide-y divide-line border-y border-line">
              {lines.map((line) => (
                <li key={line.warning}>
                  {line.notes > 0 ? (
                    <Line of={of} line={line} />
                  ) : (
                    <div className="flex items-baseline gap-6 py-2">
                      <Said line={line} />
                    </div>
                  )}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </Part>
  );
}
