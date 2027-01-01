import { useId, useRef, useState, type ReactNode } from "react";

import { timestamp } from "@/api/boundary";
import type { PageNode, Timestamp } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { PageGlyph, pageRef, RowTitle, useSpaces, useTree } from "@/features/tree";
import { fromNow } from "@/lib/from-now";
import { PageHeading } from "@/lib/page-heading";
import { Skeleton } from "@/ui";

import { focusStill } from "@/lib/focus";
import { FirstLook } from "./first-look";
import { PageLink } from "./page-link";
import { useFavourites, useRecent, type Kept } from "./personal";
import { pathOf, shortPath, type Sources } from "./place";
import { RoleLine, Ways } from "./ways";

/** How many of the pages opened last the home screen lists. */
const RECENT_LISTED = 12;

interface Entry {
  page: PageNode;
  /** When the person opened it, for the list that says so. */
  visited: Timestamp | null;
}

function Row({
  entry: { page, visited },
  sources,
  now,
}: {
  entry: Entry;
  sources: Sources;
  now: Timestamp;
}) {
  const { slug } = useWorkspace();
  return (
    <li>
      <PageLink
        to="/w/$slug/p/$pageRef"
        params={{ slug, pageRef: pageRef(page) }}
        className="grid min-h-10 grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2.5 rounded-sm px-2 py-1.5 text-base text-ink hover:bg-hover active:bg-pressed"
      >
        <PageGlyph icon={page.icon} kind={page.kind} />
        <span className="flex min-w-0 font-medium">
          <RowTitle title={page.title} />
        </span>
        <span className="col-start-2 row-start-2 flex min-w-0 items-baseline gap-1.5 text-xs text-ink-muted shell:col-start-3 shell:row-start-1 shell:max-w-72">
          <span dir="auto" className="min-w-0 truncate">
            {shortPath(pathOf(sources, page))}
          </span>
          {visited !== null && (
            <time dateTime={visited} className="shrink-0 text-ink-faint">
              {fromNow(visited, now)}
            </time>
          )}
        </span>
      </PageLink>
    </li>
  );
}

interface ListProps {
  title: string;
  /** What the list is for, shown while it has nothing in it. */
  empty: string;
  entries: readonly Entry[] | undefined;
  kept: Pick<Kept<unknown>, "failed" | "retry">;
  sources: Sources | null;
  now: Timestamp;
}

function List({ title, empty, entries, kept, sources, now }: ListProps) {
  const heading = useId();
  let body: ReactNode;
  if (kept.failed) {
    body = (
      <p className="px-2 text-sm text-ink-muted">
        This list could not be loaded.{" "}
        <button
          type="button"
          className="font-medium text-accent-text underline underline-offset-[3px]"
          onClick={kept.retry}
        >
          Try again
        </button>
      </p>
    );
  } else if (entries === undefined || sources === null) {
    body = (
      <div aria-hidden="true" className="grid gap-2 px-2 py-1">
        <Skeleton className="h-5 w-2/3" />
        <Skeleton className="h-5 w-1/2" />
        <Skeleton className="h-5 w-3/5" />
      </div>
    );
  } else if (entries.length === 0) {
    body = <p className="px-2 text-sm text-pretty text-ink-muted">{empty}</p>;
  } else {
    body = (
      <ul className="grid gap-px">
        {entries.map((entry) => (
          <Row key={entry.page.id} entry={entry} sources={sources} now={now} />
        ))}
      </ul>
    );
  }
  return (
    <section aria-labelledby={heading} className="mt-9">
      <h2 id={heading} className="mb-2 px-2 text-sm font-semibold text-ink-muted">
        {title}
      </h2>
      {body}
    </section>
  );
}

/** The pages of a kept list that the reader can still open. */
function entriesOf<Item extends { page_id: PageNode["id"] }>(
  list: readonly Item[] | undefined,
  sources: Sources | null,
  visitedOf: (item: Item) => Timestamp | null,
): Entry[] | undefined {
  if (list === undefined || sources === null) return undefined;
  return list.flatMap((item) => {
    const page = sources.tree.byId.get(item.page_id);
    return page === undefined ? [] : [{ page, visited: visitedOf(item) }];
  });
}

/**
 * What `/w/$slug` shows: where the person left off, and what they keep at hand. Both lists are
 * the ones the workspace holds already, so the screen is there without a request of its own.
 */
export function HomePanel() {
  const { name } = useWorkspace();
  const me = useMe().user_id;
  const state = useTree();
  const spaces = useSpaces();
  const panel = useRef<HTMLDivElement>(null);
  const recent = useRecent();
  const favourites = useFavourites();
  // The clock when the screen was drawn: a list that changed under the reader would be worse.
  const [now] = useState(() => timestamp(new Date()));
  const sources: Sources | null =
    state.status === "ready" && spaces !== undefined ? { tree: state.tree, spaces, me } : null;
  const opened = entriesOf(recent.list, sources, ({ visited_at }) => visited_at);

  return (
    <div ref={panel} className="mx-auto max-w-measure px-gutter py-10 shell:py-14">
      <PageHeading title={name} className="wrap-anywhere" />
      <RoleLine />
      {spaces !== undefined && !recent.failed && (
        <FirstLook
          spaces={spaces}
          opened={recent.list?.length}
          onRead={() => focusStill(panel.current?.querySelector("h1"))}
        />
      )}
      <List
        title="Recently opened"
        empty="The pages you open are listed here, the last one first."
        entries={opened?.slice(0, RECENT_LISTED)}
        kept={recent}
        sources={sources}
        now={now}
      />
      <List
        title="Favourites"
        empty="Mark a page as a favourite from its menu, and it is kept here and in the sidebar."
        entries={entriesOf(favourites.list, sources, () => null)}
        kept={favourites}
        sources={sources}
        now={now}
      />
      <Ways />
    </div>
  );
}
