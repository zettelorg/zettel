import { useEffect, useRef, useState, type ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { TrashedPage } from "@/api/types";
import { RowTitle, When } from "@/features/settings";
import { signOf } from "@/features/tree";
import { useRowWindow } from "@/lib/rowWindow";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { Button, FormError, Icon } from "@/ui";

/** How tall a row is, in pixels: every row the same, so that only those in view are drawn. */
const ROW = 60;
const ROW_FOR_A_FINGER = 72;
/** The next part is asked for when this many rows are left below the ones that are drawn. */
const NEAR_THE_END = 20;

export const shownTitle = ({ title }: TrashedPage) => (title === "" ? "Untitled" : title);

function PageCell({ page }: { page: TrashedPage }) {
  return (
    <span className="flex min-w-0 items-center gap-3">
      <span aria-hidden="true" className="grid size-6 shrink-0 place-items-center text-ink-muted">
        {page.icon ?? <Icon icon={signOf(page.kind)} />}
      </span>
      <RowTitle
        title={shownTitle(page)}
        detail={
          <>
            Moved to the trash <When at={page.at} form="relative" /> by{" "}
            {page.by === null ? "an account that was deleted" : <bdi>{page.by.display_name}</bdi>}
          </>
        }
      />
    </span>
  );
}

/** What is known of the parts of the trash that are not loaded yet. */
export interface MoreOfTheTrash {
  /** The server says that there are older pages. How many, it does not say. */
  has: boolean;
  loading: boolean;
  /** Why the next part did not come, or `null`. What is loaded stays as it is. */
  failed: Error | null;
  onMore: () => void;
}

export interface TrashRowsProps {
  /** Names the table for screen readers. */
  caption: string;
  pages: readonly TrashedPage[];
  /** What can be done with a row, or nothing while the list may be out of date. */
  actions: ((page: TrashedPage) => ReactNode) | undefined;
  more: MoreOfTheTrash;
}

/**
 * The pages in the trash as a table that draws only the rows in view, however many parts are
 * loaded. The next part is asked for when the end comes near, and by a button. The row that holds
 * the focus stays drawn when it is scrolled away.
 */
export function TrashRows({ caption, pages, actions, more }: TrashRowsProps) {
  const rowHeight = useMediaQuery("(pointer: coarse)") ? ROW_FOR_A_FINGER : ROW;
  const [focused, setFocused] = useState<number | null>(null);
  const { scrollRef, totalHeight, rows } = useRowWindow({
    count: pages.length,
    rowHeight,
    pinnedIndex: focused,
  });
  const lastDrawn = Math.max(-1, ...rows.map(({ index }) => index));
  const nearTheEnd = more.has && lastDrawn >= pages.length - NEAR_THE_END;
  const latest = useRef(more);
  useEffect(() => {
    latest.current = more;
  });
  useEffect(() => {
    const { loading, failed, onMore } = latest.current;
    // After a failure the person asks again: asking by itself would go on for ever.
    if (nearTheEnd && !loading && failed === null) onMore();
  }, [nearTheEnd, pages.length]);

  return (
    <>
      <div
        role="table"
        aria-label={caption}
        // Not known while the server has more: it says that there is more, not how much.
        aria-rowcount={more.has ? -1 : pages.length}
        className="-mx-2.5 text-sm"
      >
        <div
          ref={scrollRef}
          role="rowgroup"
          className="max-h-[calc(100dvh-17rem)] min-h-40 overflow-y-auto border-y border-line"
        >
          <div className="relative" style={{ height: totalHeight }}>
            {rows.map(({ index, top }) => {
              const page = pages[index];
              if (page === undefined) return null;
              return (
                <div
                  key={page.id}
                  role="row"
                  aria-rowindex={index + 1}
                  style={{ top, height: rowHeight }}
                  className="absolute inset-x-0 flex items-center gap-3 border-b border-line px-2.5"
                  onFocus={() => setFocused(index)}
                >
                  <div role="rowheader" className="min-w-0 flex-1">
                    <PageCell page={page} />
                  </div>
                  {actions !== undefined && (
                    <div role="cell" className="shrink-0">
                      {actions(page)}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </div>
      {more.failed !== null && (
        <FormError className="mt-4">
          The next part of the trash could not be loaded. {errorMessage(more.failed)} What is shown
          above is as the server last said.
        </FormError>
      )}
      {more.has && (
        <div className="mt-4 flex items-center gap-3 text-sm text-ink-muted">
          <Button onClick={more.onMore} loading={more.loading}>
            {more.failed === null ? "Show more" : "Try again"}
          </Button>
          There are older pages in the trash.
        </div>
      )}
    </>
  );
}
