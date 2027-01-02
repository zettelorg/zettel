import { Link } from "@tanstack/react-router";
import { useRef } from "react";

import { errorMessage } from "@/api/errors";
import type { ImportId, ImportItem, ImportWarning, PageId, SkipCount } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageRef, UNTITLED } from "@/features/tree";
import { showMore } from "@/lib/more-rows";
import { Button, FormError, Skeleton } from "@/ui";

import { counted, many } from "./numbers";
import { useItems, type WhichItems } from "./use-import";
import { skipWords, typeName } from "./note-words";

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

/**
 * What a warning about this note is about: addresses, names of files and pieces of its text. They
 * come out of a file that anybody can have made, so they are text, and nothing that one can press.
 */
function Details({ item, warning }: { item: ImportItem; warning: ImportWarning }) {
  const all = item.note.is === "shown" ? item.note.details : [];
  const about = all.find((details) => details.warning === warning);
  if (about === undefined || about.texts.length === 0) return null;
  return (
    <ul className="mt-1 flex flex-col gap-0.5 text-sm text-ink-muted">
      {about.texts.map(({ text, count }) => (
        <li key={text}>
          <bdi className="wrap-anywhere">{text}</bdi>
          {count > 1 && <span className="tabular-nums"> ({counted(count)}×)</span>}
        </li>
      ))}
      {about.more > 0 && <li>and {counted(about.more)} more</li>}
    </ul>
  );
}

/** One note, with what the list is there to say about it. */
function Row({ item, which }: { item: ImportItem; which: WhichItems }) {
  const { state, note } = item;
  const warning = "warning" in which ? which.warning : null;
  const times = item.warnings.find((told) => told.warning === warning)?.count ?? 0;
  const page = "page_id" in state ? state.page_id : null;
  return (
    // It takes the focus when it is the first of a part that was asked for.
    <li tabIndex={-1} className="py-2 text-base outline-offset-2">
      <span className="flex flex-wrap items-baseline gap-x-2">
        {page !== null && titleOf(item) !== null ? (
          <PageLink page={page} item={item} />
        ) : (
          <Title item={item} />
        )}
        <span className="text-sm text-ink-muted">{typeName(item.note_type)}</span>
        {warning !== null && note.is === "shown" && note.above !== null && (
          <span className="text-sm text-ink-muted">
            below <bdi className="wrap-anywhere">{note.above === "" ? UNTITLED : note.above}</bdi>
          </span>
        )}
        {times > 1 && <span className="ms-auto text-sm tabular-nums">{counted(times)}×</span>}
      </span>
      {warning !== null && <Details item={item} warning={warning} />}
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
  /** Those in one state, or those that a line of the report is about. */
  which: WhichItems;
  /** What the list holds, for whoever cannot see it: "Notes that are left out". */
  label: string;
}

/**
 * Some notes of an import, in the order of the export, each with its title
 * and its type. They come five hundred at a time, and the rest on request.
 */
export function Items({ of, which, label }: ItemsProps) {
  const list = useRef<HTMLUListElement>(null);
  const items = useItems(of, which);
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
          <Row key={item.ordinal} item={item} which={which} />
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
