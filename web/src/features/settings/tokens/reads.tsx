import { useState } from "react";

import type { TokenReads } from "@/api/types";
import { Button } from "@/ui";

import { formatDay, readWords } from "./activity-words";
import { useTokenReads } from "./use-activity";

/** How many lines are shown before somebody asks for the rest. */
const AT_FIRST = 5;

const keyOf = (line: TokenReads) => `${line.day} ${line.token_id}`;

/**
 * How much each token read, a line per day, the latest first: so that a person sees that a
 * program read 900 pages last night. Reading changes nothing, so it is not in the list below.
 * Nothing is shown while nothing was read, or while that is not known.
 */
export function Reads() {
  const reads = useTokenReads();
  const [all, setAll] = useState(false);
  const lines = (reads.data ?? []).filter(({ pages, searches }) => pages + searches > 0);
  if (lines.length === 0) return null;
  const shown = all ? lines : lines.slice(0, AT_FIRST);
  return (
    <div className="mb-5">
      <h3 className="text-sm font-medium text-ink">Read and searched, by day</h3>
      <ul className="mt-1.5 flex flex-col gap-1 text-sm">
        {shown.map((line) => (
          <li key={keyOf(line)} className="break-words">
            <span className="text-ink-muted">{formatDay(line.day)}:</span> {line.token_name}{" "}
            {readWords(line)}.
          </li>
        ))}
      </ul>
      {lines.length > AT_FIRST && !all && (
        <Button size="sm" variant="ghost" className="mt-1.5 -ml-2" onClick={() => setAll(true)}>
          Show the days before
        </Button>
      )}
    </div>
  );
}
