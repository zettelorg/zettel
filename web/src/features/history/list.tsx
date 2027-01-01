import { useEffect, useRef, useState } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import type { KeptVersion, PageNode, Timestamp, VersionId } from "@/api/types";
import { fromNow } from "@/lib/from-now";
import { Button, FormError, Skeleton } from "@/ui";

import { focusShown } from "@/lib/focus";
import { Naming } from "./naming";
import type { Where } from "./queries";
import { Choice, useArrowClicks, VersionRow } from "./row";
import { dayOf, editorName } from "./words";

/** What is chosen: the page as it is, or one of its versions. */
export type Chosen = "now" | VersionId;

/** The list as it was asked for. The result of `useInfiniteQuery(versionsQuery(…))` is one. */
export interface Listed {
  data: readonly KeptVersion[] | undefined;
  error: Error | null;
  isFetching: boolean;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => unknown;
  refetch: () => unknown;
}

/** The versions of each day under the name of that day, newest first as they came. */
function byDay(versions: readonly KeptVersion[], now: Timestamp): [string, KeptVersion[]][] {
  const days: [string, KeptVersion[]][] = [];
  for (const version of versions) {
    const day = dayOf(version.at, now);
    const last = days.at(-1);
    if (last?.[0] === day) last[1].push(version);
    else days.push([day, [version]]);
  }
  return days;
}

/** When the page was last edited and by whom, as the line of "Now" says it. */
function nowWords({ updated_at, edited_by }: PageNode, now: Timestamp): string {
  const when = `Edited ${fromNow(updated_at, now)}`;
  return edited_by === null ? when : `${when} by ${editorName(edited_by)}`;
}

function Loading() {
  return (
    <div role="status" aria-label="Loading the versions" aria-busy="true" className="px-2.5 py-2">
      {[0, 1, 2].map((row) => (
        <div key={row} className="flex flex-col gap-2 py-2.5">
          <Skeleton className="w-16" />
          <Skeleton className="w-32" />
        </div>
      ))}
    </div>
  );
}

const NO_ACCESS = "You can no longer edit this page, so its older versions are closed to you.";

/** The list could not be read: why, and the way to ask again, unless asking is refused for good. */
function Failed({ list }: { list: Listed }) {
  const isRefused = errorCode(list.error) === "forbidden";
  return (
    <div className="flex flex-col items-start gap-2 px-2.5 py-2">
      <FormError>
        {isRefused ? NO_ACCESS : `The versions could not be loaded. ${errorMessage(list.error)}`}
      </FormError>
      {!isRefused && (
        <Button size="sm" loading={list.isFetching} onClick={() => void list.refetch()}>
          Try again
        </Button>
      )}
    </div>
  );
}

const NONE_YET =
  "No older version is kept yet. One is kept about every ten minutes while a page is written, and when everybody has left it.";

/** What follows the versions that are there: more of them, or why there are none. */
function After({ list }: { list: Listed }) {
  if (list.data === undefined) return list.error === null ? <Loading /> : <Failed list={list} />;
  return (
    <>
      {list.data.length === 0 && (
        <p className="px-2.5 py-2 text-xs text-pretty text-ink-muted">{NONE_YET}</p>
      )}
      {/* A list that was there and could not be read again is still shown, and says so. */}
      {list.error !== null && <Failed list={list} />}
      {list.hasNextPage && (
        <div className="px-2.5 py-2">
          <Button
            size="sm"
            loading={list.isFetchingNextPage}
            onClick={() => void list.fetchNextPage()}
          >
            Show older versions
          </Button>
        </div>
      )}
    </>
  );
}

export interface VersionListProps {
  where: Where;
  node: PageNode;
  list: Listed;
  now: Timestamp;
  chosen: Chosen;
  onChoose: (chosen: Chosen) => void;
  /** Shows what is chosen, where the list and the text are two steps. */
  onOpen: () => void;
}

/**
 * The versions of a page, newest first, under the day each was kept, with the page as it is now
 * at the top. One of them is chosen at any time. The chosen version can be named in its line.
 */
export function VersionList({
  where,
  node,
  list,
  now,
  chosen,
  onChoose,
  onOpen,
}: VersionListProps) {
  const [naming, setNaming] = useState<VersionId | null>(null);
  const versions = list.data ?? [];
  const group = useRef<HTMLDivElement>(null);
  const clicks = useArrowClicks();
  // The field that named a version had the focus, and is gone: its line takes the focus back.
  const named = useRef(naming);
  useEffect(() => {
    const before = named.current;
    named.current = naming;
    if (before === null || naming !== null) return;
    focusShown(group.current?.querySelector<HTMLElement>("input[type=radio]:checked"));
  }, [naming]);
  return (
    <div className="flex flex-col p-1.5">
      <div ref={group} role="radiogroup" aria-label="Versions" className="flex flex-col">
        <Choice
          value="now"
          isChosen={chosen === "now"}
          onChoose={() => onChoose("now")}
          onOpen={onOpen}
          clicks={clicks}
        >
          <span className="font-medium">Now</span>
          <span className="text-xs text-ink-muted wrap-anywhere">{nowWords(node, now)}</span>
        </Choice>
        {byDay(versions, now).map(([day, ofDay]) => (
          <div key={day} role="group" aria-label={day}>
            <p
              aria-hidden="true"
              className="px-2.5 pt-3.5 pb-1 text-xs font-semibold text-ink-faint"
            >
              {day}
            </p>
            <ul>
              {ofDay.map((version) =>
                naming === version.id ? (
                  <li key={version.id}>
                    <Naming where={where} version={version} onClose={() => setNaming(null)} />
                  </li>
                ) : (
                  <VersionRow
                    key={version.id}
                    version={version}
                    isChosen={chosen === version.id}
                    onChoose={() => onChoose(version.id)}
                    onOpen={onOpen}
                    clicks={clicks}
                    onName={() => setNaming(version.id)}
                  />
                ),
              )}
            </ul>
          </div>
        ))}
      </div>
      <After list={list} />
    </div>
  );
}
