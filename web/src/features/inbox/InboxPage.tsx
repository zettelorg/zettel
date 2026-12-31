import { useInfiniteQuery, type UseInfiniteQueryResult } from "@tanstack/react-query";
import { Mail } from "lucide-react";
import { useState } from "react";

import type { NotificationId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { PageHeading } from "@/lib/page-heading";
import { Button, EmptyState, Skeleton } from "@/ui";

import { type Mark, useMark, withMarks } from "./marking";
import { type Told, toldQuery, type Which } from "./queries";
import { useFocusKept } from "./focus";
import { Row } from "./row";

const empty: Record<Which, { title: string; description: string }> = {
  all: {
    title: "Nothing here yet",
    description:
      "You are told here when somebody mentions you in a comment, answers in a thread that you wrote in, or comments on a page that you made.",
  },
  unread: { title: "You have read everything", description: "What is new comes here by itself." },
};

type Asked = Pick<
  UseInfiniteQueryResult<Told>,
  | "isError"
  | "isFetching"
  | "refetch"
  | "hasNextPage"
  | "isFetchingNextPage"
  | "isFetchNextPageError"
  | "fetchNextPage"
> & { data: Told | undefined };

function Failed({ onAgain, isAsking }: { onAgain: () => void; isAsking: boolean }) {
  return (
    <p className="flex flex-wrap items-center gap-2 px-2 text-sm text-ink-muted">
      <span role="alert">Could not load the inbox</span>
      <Button variant="ghost" size="sm" loading={isAsking} onClick={onAgain}>
        Try again
      </Button>
    </p>
  );
}

function More({ asked }: { asked: Asked }) {
  const next = () => void asked.fetchNextPage();
  if (asked.isFetchNextPageError) {
    return <Failed onAgain={next} isAsking={asked.isFetchingNextPage} />;
  }
  if (!asked.hasNextPage) return null;
  return (
    <Button
      variant="ghost"
      data-older=""
      className="mt-2"
      loading={asked.isFetchingNextPage}
      onClick={next}
    >
      Show older
    </Button>
  );
}

/** The parts of the list that were read. There is a newest notification, and so a list. */
type Parts = Told["pages"];

/** What there is to show of the inbox. */
type Standing =
  | { is: "asked" }
  | { is: "failed" }
  | { is: "empty" }
  | { is: "read"; parts: Parts }
  /** Something is unread, up to the newest that is shown: what came after it is not in here. */
  | { is: "unread"; parts: Parts; newest: NotificationId };

export function standingOf({ data, isError }: Pick<Asked, "data" | "isError">): Standing {
  if (data === undefined) return { is: isError ? "failed" : "asked" };
  const parts = data.pages;
  const all = parts.flatMap(({ items }) => items);
  const [newest] = all;
  if (newest === undefined) return { is: "empty" };
  return all.some(({ state }) => state === "unread")
    ? { is: "unread", parts, newest: newest.id }
    : { is: "read", parts };
}

interface ListedProps {
  which: Which;
  parts: Parts;
  onMark: (mark: Mark) => void;
}

const Listed = ({ which, parts, onMark }: ListedProps) => (
  <ul aria-label={which === "all" ? "Inbox" : "Unread"} className="grid gap-px">
    {parts.flatMap(({ items, named }) =>
      items.map((told) => <Row key={told.id} told={told} named={named} onMark={onMark} />),
    )}
  </ul>
);

function Shown({ which, asked, onMark }: Omit<ListedProps, "parts"> & { asked: Asked }) {
  const standing = standingOf(asked);
  switch (standing.is) {
    case "asked":
      return (
        <div role="status" aria-label="Loading the inbox" aria-busy="true" className="grid gap-2">
          <Skeleton shape="block" className="h-10" />
          <Skeleton shape="block" className="h-10" />
        </div>
      );
    case "failed":
      return <Failed onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />;
    case "empty":
      return <EmptyState icon={Mail} {...empty[which]} />;
    case "read":
    case "unread":
      return (
        <>
          <Listed which={which} parts={standing.parts} onMark={onMark} />
          <More asked={asked} />
        </>
      );
  }
}

/** `/w/$slug/inbox`: what the person was told in the workspace, the newest first. */
export function InboxPage() {
  const { id, name } = useWorkspace();
  const [which, setWhich] = useState<Which>("all");
  const { marks, mark } = useMark(id);
  const told = useInfiniteQuery(toldQuery(id, which));
  const asked = { ...told, data: told.data && withMarks(told.data, marks) };
  const standing = standingOf(asked);
  const place = useFocusKept();
  const isOnly = which === "unread";
  return (
    <div ref={place} className="mx-auto max-w-measure px-gutter py-10 shell:py-14">
      <PageHeading title="Inbox" />
      <p className="mt-2 text-sm text-pretty text-ink-muted">
        What people told you in <bdi>{name}</bdi>.
      </p>
      <div className="mt-6 mb-2 flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          aria-pressed={isOnly}
          className="aria-pressed:bg-selected aria-pressed:text-selected-ink"
          onClick={() => setWhich(isOnly ? "all" : "unread")}
        >
          Unread only
        </Button>
        {standing.is === "unread" && (
          <Button size="sm" onClick={() => mark({ mark: "through", id: standing.newest })}>
            All as read
          </Button>
        )}
      </div>
      <Shown which={which} asked={asked} onMark={mark} />
    </div>
  );
}
