import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";

import type {
  GroupKey,
  PageId,
  PublicDatabase,
  PublicGrouping,
  PublicLinkSecret,
  PublicNamedValue,
  PublicPageRef,
  PublicRow,
  PublicRowsGroup,
  PublicView,
} from "@/api/types";
import { ScrollStop, UNTITLED } from "@/features/blocks";
import { Button, Skeleton } from "@/ui";

import { hrefOf } from "./address";
import { rowsQuery } from "./rows-query";
import { PageSign, ShownValue, SOMEBODY } from "./shown-value";

import "./shown-database.css";

interface RowsProps {
  secret: PublicLinkSecret;
  database: PageId;
  view: PublicView;
}

type Query = ReturnType<typeof useRows>;

/** Rows as they have come so far, each once: the list can have changed between two parts of it. */
function useRows(
  { secret, database, view }: RowsProps,
  { group, from, isWanted }: { group: GroupKey | null; from: PageId | null; isWanted: boolean },
) {
  const asked = useInfiniteQuery({
    ...rowsQuery({ secret, page_id: database, view_id: view.id, group, from }),
    enabled: isWanted,
  });
  const items = asked.data?.pages.flatMap((part) => part.items) ?? [];
  const keys = items.map((row) => `${row.group ?? ""} ${row.page_id}`);
  return { ...asked, rows: items.filter((_, at) => keys.indexOf(keys[at] ?? "") === at) };
}

interface TableProps {
  secret: PublicLinkSecret;
  view: PublicView;
  rows: readonly PublicRow[];
  caption: string;
}

/** Rows with what they have in the columns of the view. The name of each leads to its page. */
function Table({ secret, view, rows, caption }: TableProps) {
  const href = ({ page_id }: Pick<PublicPageRef, "page_id">) => hrefOf(secret, page_id);
  return (
    <div className="vd-scroll" data-scrolls="">
      <ScrollStop label="Table. The arrow keys scroll it." />
      <table className="vd-table">
        <caption className="sr-only">{caption}</caption>
        <thead>
          <tr>
            <th scope="col" className="vd-name" style={{ width: view.title_width ?? undefined }}>
              Name
            </th>
            {view.columns.map(({ property_id, name, width }) => (
              <th key={property_id} scope="col" dir="auto" style={{ width: width ?? undefined }}>
                {name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.page_id}>
              <th scope="row" className="vd-name">
                <a href={href(row)} className="vd-link inline-flex items-center gap-1.5">
                  <PageSign {...row} />
                  <bdi>{row.title || UNTITLED}</bdi>
                </a>
              </th>
              {view.columns.map(({ property_id }) => {
                const cell = row.values.find((one) => one.property_id === property_id);
                return (
                  <td key={property_id}>
                    {cell !== undefined && <ShownValue value={cell.value} hrefOf={href} />}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** The way to the rows that come after these, and what to do if they did not come. */
function MoreRows({ query, onMore }: { query: Query; onMore: () => void }) {
  return (
    <div className="mt-3 text-sm">
      {query.isError && (
        <p role="alert" className="mb-2">
          These rows could not be loaded.
        </p>
      )}
      <Button size="sm" loading={query.isFetching} onClick={onMore}>
        {query.isError ? "Try again" : "Show more rows"}
      </Button>
    </div>
  );
}

/** What a group is called: an option, a person, a box with or without a tick, or that there is no value. */
function nameOfGroup({ group, name }: PublicRowsGroup, by: PublicGrouping): string {
  if (group === "none") return `No ${by.name}`;
  if (by.kind === "checkbox") return group === "true" ? by.name : `Not ${by.name}`;
  return name ?? SOMEBODY;
}

interface GroupProps extends RowsProps {
  by: PublicGrouping;
  group: PublicRowsGroup;
  /** Those that came with all groups. */
  first: readonly PublicRow[];
  /** Asks for all groups anew. */
  onAnew: () => Promise<unknown>;
}

/** One group with its rows. Those that did not come with the others are asked for when the visitor wants them. */
function Group({ by, group, first, onAnew, ...of }: GroupProps) {
  const [isWanted, setWanted] = useState(false);
  // A group that was asked for anew can have come as a whole.
  const isWhole = first.length >= group.count;
  const more = useRows(of, {
    group: group.group,
    from: group.next,
    isWanted: isWanted && !isWhole,
  });
  const rows = [...first, ...more.rows];
  const name = nameOfGroup(group, by);
  const isMore = more.data === undefined ? rows.length < group.count : more.hasNextPage;
  const onMore = () => {
    if (!isWanted) setWanted(true);
    // The row after which they go on can be gone, and only the groups say after which one they go on now.
    else if (more.isError) void onAnew().then(() => more.refetch());
    else void more.fetchNextPage();
  };
  return (
    <div>
      <h3 className="vd-group">
        <bdi>{name}</bdi> <span className="font-normal text-ink-muted">{group.count}</span>
      </h3>
      {rows.length > 0 && <Table secret={of.secret} view={of.view} rows={rows} caption={name} />}
      {isMore && <MoreRows query={more} onMore={onMore} />}
    </div>
  );
}

/** What a view has: its rows, in its groups if it has any. */
function View(of: RowsProps) {
  const { view, secret } = of;
  const query = useRows(of, { group: null, from: null, isWanted: true });
  const all = query.data?.pages[0];
  if (query.isLoadingError) {
    return <MoreRows query={query} onMore={() => void query.refetch()} />;
  }
  if (all === undefined) return <Skeleton shape="block" className="h-24 w-full" />;
  if (all.count === 0) return <p className="py-3 text-sm text-ink-muted">No rows here.</p>;
  // The last row that came can be gone by now, and nothing goes on after it: then the list is read anew.
  const onMore = () => void (query.isError ? query.refetch() : query.fetchNextPage());
  const by = view.group_by;
  if (by !== null) {
    return all.groups.map((group) => (
      <Group
        key={group.group}
        {...of}
        by={by}
        group={group}
        first={all.items.filter((row) => row.group === group.group)}
        onAnew={query.refetch}
      />
    ));
  }
  return (
    <>
      <Table secret={secret} view={view} rows={query.rows} caption={view.name} />
      {query.hasNextPage && <MoreRows query={query} onMore={onMore} />}
    </>
  );
}

export interface ShownDatabaseProps {
  secret: PublicLinkSecret;
  page: PageId;
  database: PublicDatabase;
}

/**
 * A database behind a public link that shows values: its views as they were saved, to be read. Each of them is a table here, a board
 * one with its groups: nothing can be moved, and every column can be read. A name leads to the page of its row.
 */
export function ShownDatabase({ secret, page, database: { views } }: ShownDatabaseProps) {
  // By its id: the views can have another order when the page is read again.
  const [chosen, setChosen] = useState<PublicView["id"] | null>(null);
  const view = views.find(({ id }) => id === chosen) ?? views[0];
  if (view === undefined) return null;
  return (
    <section aria-label="Rows" className="mt-6">
      {views.length > 1 && (
        <div role="group" aria-label="Views" className="mb-3 flex flex-wrap gap-1">
          {views.map(({ id, name }) => (
            <Button
              key={id}
              size="sm"
              variant={view.id === id ? "outline" : "ghost"}
              aria-pressed={view.id === id}
              onClick={() => setChosen(id)}
            >
              <bdi>{name}</bdi>
            </Button>
          ))}
        </div>
      )}
      <View key={view.id} secret={secret} database={page} view={view} />
    </section>
  );
}

/** What a row has in the columns of its database, under its title. */
export function RowValues({
  secret,
  values,
}: {
  secret: PublicLinkSecret;
  values: readonly PublicNamedValue[];
}) {
  return (
    <dl className="vd-values">
      {values.map(({ name, value }) => (
        // No two columns of a database have one name.
        <div key={name} className="contents">
          <dt dir="auto">{name}</dt>
          <dd>
            <ShownValue value={value} hrefOf={({ page_id }) => hrefOf(secret, page_id)} />
          </dd>
        </div>
      ))}
    </dl>
  );
}
