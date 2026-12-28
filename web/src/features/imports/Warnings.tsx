import type { WarningTotal } from "@/api/types";
import { VisuallyHidden } from "@/ui";

import { counted, many } from "./numbers";
import { Part } from "./parts";
import { shownWarnings } from "./report-math";

export interface WarningsProps {
  warnings: readonly WarningTotal[];
  /** Before the import: "will", after it: "does". */
  title: string;
}

/**
 * What differs from the original, in words, under what it means for the pages: from pages that
 * are empty down to what only looks different. Each line says how often it happens.
 */
export function Warnings({ warnings, title }: WarningsProps) {
  const groups = shownWarnings(warnings);
  if (groups.length === 0) return null;
  return (
    <Part title={title}>
      <div className="flex max-w-[36rem] flex-col gap-4">
        {groups.map(({ title: group, lines }) => (
          <div key={group}>
            <h4 className="text-sm font-medium text-ink-muted">{group}</h4>
            <ul className="mt-1 divide-y divide-line border-y border-line">
              {lines.map(({ warning, what, count, notes }) => (
                <li key={warning} className="flex items-baseline justify-between gap-6 py-2">
                  <span className="min-w-0 text-base text-pretty">{what}</span>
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
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </Part>
  );
}
