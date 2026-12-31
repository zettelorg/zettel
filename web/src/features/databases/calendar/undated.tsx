import { ChevronRight } from "lucide-react";
import { useState } from "react";

import type { Property, SearchRows, View } from "@/api/types";
import { TITLE, valueText } from "@/features/properties";
import { cx, Icon } from "@/ui";

import { useShown } from "../context";
import { questionOf, rowsDependOn, useSheet } from "../use-database";
import { useToday } from "../use-today";

/** The rows of the view without a day. `null`: a program has set filters for it that leave no room for one more. */
function without(date: Property, view: View, asked: SearchRows): SearchRows | null {
  const { filters, fits, filter_groups } = { ...view, ...asked };
  const none = { property: date.id, is: "empty" } as const;
  if (fits === "all" || filters.length + filter_groups.length < 2) {
    return { ...asked, fits: "all", filters: [...filters, none], filter_groups };
  }
  if (filter_groups.length > 0) return null;
  return { ...asked, fits: "all", filters: [none], filter_groups: [{ fits: "any", filters }] };
}

function Rows({ question }: { question: SearchRows }) {
  const { database, view, desk, onOpen, editable } = useShown();
  const [isOpen, setOpen] = useState(false);
  const depends = rowsDependOn(database, view, question, useToday());
  const [sheet, rows] = useSheet(desk, question, depends, null);
  if (rows.count === 0) return null;
  const [set] = rows.sets;
  const ids = [...(set?.ids ?? []), ...(set?.tail ?? [])];
  return (
    <section aria-label="Rows without a date" className="border-b border-line py-1 text-sm">
      <button
        type="button"
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
        className="flex h-control items-center gap-1.5 rounded-sm px-1 text-ink-muted hover:bg-hover hover:text-ink"
      >
        <Icon icon={ChevronRight} size="sm" className={cx(isOpen && "rotate-90")} />
        {rows.count === 1 ? "1 row has no date" : `${rows.count} rows have no date`}
      </button>
      {isOpen && (
        <>
          {editable && <p className="px-1.5 text-xs text-ink-muted">Open one to give it a day.</p>}
          <ul className="max-h-64 overflow-y-auto">
            {ids.map((id) => (
              <li key={id}>
                <button
                  type="button"
                  data-entry={id}
                  onClick={() => onOpen(id)}
                  className="flex min-h-control w-full items-center rounded-sm px-1.5 text-left hover:bg-hover"
                >
                  <bdi className="truncate">{valueText(rows.valueOf(id, TITLE)) || "Untitled"}</bdi>
                </button>
              </li>
            ))}
          </ul>
          {set !== undefined && set.missing > 0 && (
            <button
              type="button"
              onClick={() => sheet.rows.want(set.key, ids.length + 50)}
              className="rounded-sm px-1.5 text-ink-muted underline underline-offset-2"
            >
              Show more ({set.missing})
            </button>
          )}
        </>
      )}
    </section>
  );
}

/** What a calendar cannot show: a line that says how many rows have no day, and lists them. */
export function Undated({ date }: { date: Property }) {
  const { database, view, own } = useShown();
  const question = without(date, view, questionOf(database, view, own));
  return question === null ? null : <Rows question={question} />;
}
