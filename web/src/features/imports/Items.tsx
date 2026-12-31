import { Link } from "@tanstack/react-router";
import { useRef } from "react";

import { errorMessage } from "@/api/errors";
import type { ImportId, ImportItem, PageId, SkipCount } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageRef, UNTITLED } from "@/features/tree";
import { showMore } from "@/lib/more-rows";
import { Button, FormError, Skeleton } from "@/ui";

import { counted, many } from "./numbers";
import { useItems } from "./use-import";
import { skipWords, typeName } from "./note-words";

/** The states of a note that the screens list one by one. */
export type Listed = "skipped" | "failed";

/** An admin sees that somebody imports a note, and not which. */
const titleOf = ({ note }: ImportItem): string | null => (note.is === "shown" ? note.title : null);

function Title({ item }: { item: ImportItem }) {
  const title = titleOf(item);
  if (title === null) return <span className="text-ink-muted">A note of somebody else's</span>;
  return <bdi className="font-medium wrap-anywhere">{title === "" ? UNTITLED : title}</bdi>;
}

function PageLink({ page, item }: { page: PageId; item: ImportItem }) {
  const { slug } = useWorkspace();
  return (
    <Link
      to="/w/$slug/p/$pageRef"
      params={{ slug, pageRef: pageRef({ id: page, title: titleOf(item) ?? "" }) }}
      className="rounded-xs text-accent-text underline underline-offset-[3px]"
    >
      <Title item={item} />
    </Link>
  );
}

/** One note, with what the list is there to say about it. */
function Row({ item }: { item: ImportItem }) {
  const { state } = item;
  return (
    // It takes the focus when it is the first of a part that was asked for.
    <li tabIndex={-1} className="py-2 text-base outline-offset-2">
      <span className="flex flex-wrap items-baseline gap-x-2">
        {state.is === "failed" && titleOf(item) !== null ? (
          <PageLink page={state.page_id} item={item} />
        ) : (
          <Title item={item} />
        )}
        <span className="text-sm text-ink-muted">{typeName(item.note_type)}</span>
      </span>
      {state.is === "skipped" && (
        <span className="block text-sm text-pretty text-ink-muted">{skipWords[state.reason]}</span>
      )}
    </li>
  );
}

/**
 * The reasons with their numbers, the most frequent first. They answer most questions about what
 * is left out, and stand before the notes themselves, which are many.
 */
export function Reasons({ counts }: { counts: readonly SkipCount[] }) {
  if (counts.length === 0) return null;
  return (
    <ul
      aria-label="How many are left out for each reason"
      className="max-w-[36rem] divide-y divide-line border-y border-line text-base"
    >
      {counts
        .toSorted((one, other) => other.notes - one.notes)
        .map(({ reason, notes }) => (
          <li key={reason} className="flex items-baseline justify-between gap-6 py-2">
            <span className="min-w-0 text-pretty">{skipWords[reason]}</span>
            <span className="shrink-0 font-medium tabular-nums">{counted(notes)}</span>
          </li>
        ))}
    </ul>
  );
}

export interface ItemsProps {
  of: ImportId;
  state: Listed;
  /** What the list holds, for whoever cannot see it: "Notes that are left out". */
  label: string;
}

/**
 * The notes of an import that are in one state, in the order of the export, each with its title
 * and its type. They come five hundred at a time, and the rest on request.
 */
export function Items({ of, state, label }: ItemsProps) {
  const list = useRef<HTMLUListElement>(null);
  const items = useItems(of, state, true);
  if (items.data === undefined) {
    if (items.error !== null) {
      return (
        <div className="flex max-w-[36rem] flex-col items-start gap-3">
          <FormError>Could not load this list. {errorMessage(items.error)}</FormError>
          <Button onClick={() => void items.refetch()} loading={items.isRefetching}>
            Try again
          </Button>
        </div>
      );
    }
    return (
      <div
        role="status"
        aria-label={`Loading: ${label}`}
        aria-busy="true"
        className="max-w-[36rem]"
      >
        <Skeleton className="w-3/5" />
        <Skeleton className="mt-4 w-2/5" />
      </div>
    );
  }
  const all = items.data.pages.flatMap((part) => part.items);
  const failed = items.isFetchNextPageError ? items.error : null;
  return (
    <>
      <ul
        ref={list}
        aria-label={label}
        className="max-w-[36rem] divide-y divide-line border-y border-line"
      >
        {all.map((item) => (
          <Row key={item.ordinal} item={item} />
        ))}
      </ul>
      {failed !== null && (
        <FormError className="max-w-[36rem]">
          The next part of this list could not be loaded. {errorMessage(failed)}
        </FormError>
      )}
      {items.hasNextPage && (
        <div className="flex items-center gap-3 text-sm text-ink-muted">
          <Button
            onClick={() => void showMore(list.current, () => items.fetchNextPage())}
            loading={items.isFetchingNextPage}
          >
            {failed === null ? "Show more" : "Try again"}
          </Button>
          {many(all.length, "note is", "notes are")} listed so far.
        </div>
      )}
    </>
  );
}
