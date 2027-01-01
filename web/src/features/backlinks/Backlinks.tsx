import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useId, useRef } from "react";

import { keys } from "@/api/keys";
import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { PageId, PageNode, WorkspaceEvent } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { PageGlyph, pageRef, RowTitle, useTree, useWorkspaceEvents } from "@/features/tree";
import { showMore } from "@/lib/more-rows";
import { Button } from "@/ui";

const W = "/api/workspaces/{workspace_id}";

/** Nothing comes before the first part of the list. */
const fromTheTop: PageId | null = null;

/**
 * Whether an announcement can change which pages link here. A link is made and taken away by
 * writing in another page, which is told as a change to that page and by nothing else; a page
 * that goes takes its links with it, and one that the reader may no longer open is not listed.
 */
function changesLinks({ type }: WorkspaceEvent): boolean {
  switch (type) {
    case "pages_changed":
    case "pages_removed":
    case "tree_changed":
    case "access_changed":
      return true;
    // On these two everything of the workspace is asked for again by whoever keeps the connection.
    case "ready":
    case "resync":
    case "spaces_changed":
    case "members_changed":
    case "workspace_changed":
    case "favorites_changed":
    case "tags_changed":
    case "values_changed":
    case "properties_changed":
    case "inbox_changed":
      return false;
  }
}

/** The pages that link to `page` and that the reader can open, a hundred at a time. */
function useBacklinks(page: PageId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const queryKey = keys.backlinks(id, page);
  useWorkspaceEvents((event) => {
    if (changesLinks(event)) void client.invalidateQueries({ queryKey });
  });
  return useInfiniteQuery({
    queryKey,
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${W}/pages/{page_id}/backlinks`,
        { path: { workspace_id: id, page_id: page }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheTop,
    getNextPageParam: nextPart,
    // The list says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
}

const row =
  "-mx-1.5 flex min-h-row items-center gap-2 rounded-sm px-1.5 py-1 text-start text-base hover:bg-hover";

/** One page that links here, under the title that the tree has for it now. */
function LinkingPage({ page }: { page: PageNode }) {
  const { slug } = useWorkspace();
  const tree = useTree();
  const now = (tree.status === "ready" ? tree.tree.byId.get(page.id) : undefined) ?? page;
  return (
    <li>
      <Link to="/w/$slug/p/$pageRef" params={{ slug, pageRef: pageRef(now) }} className={row}>
        <PageGlyph icon={now.icon} kind={now.kind} />
        <RowTitle title={now.title} />
      </Link>
    </li>
  );
}

/** One quiet line where the list would be, with the way to ask again. */
function NotLoaded({ what, onRetry }: { what: string; onRetry: () => void }) {
  return (
    <p className="mt-2 text-xs text-ink-faint">
      {what}{" "}
      <button
        type="button"
        onClick={onRetry}
        className="rounded-xs underline underline-offset-2 hover:text-ink-muted"
      >
        Try again
      </button>
    </p>
  );
}

/**
 * The pages that link to a page, at its foot. Nothing while there are none, and nothing while
 * the answer is on its way: what is below the text of a page must not move it. That they could
 * not be loaded is one quiet line, which is not the same as there being none, and no more than
 * that: the page is what was asked for, and it is there.
 */
export function Backlinks({ page }: { page: PageId }) {
  const titleId = useId();
  const list = useRef<HTMLUListElement>(null);
  const links = useBacklinks(page);
  const pages = links.data === undefined ? [] : joined(links.data);
  const failed = links.error !== null;
  if (pages.length === 0) {
    if (!failed) return null;
    return (
      <NotLoaded
        what="The pages that link here could not be loaded."
        onRetry={() => void links.refetch()}
      />
    );
  }
  return (
    <section aria-labelledby={titleId} className="mt-8 border-t border-line pt-5">
      <h2 id={titleId} className="mb-1.5 text-xs font-semibold text-ink-faint">
        Linked from
      </h2>
      <ul ref={list}>
        {pages.map((linking) => (
          <LinkingPage key={linking.id} page={linking} />
        ))}
      </ul>
      {failed && (
        // Two things can have failed, and each is asked for again in its own way: the next part
        // of the list, or the list as it is now, after something changed.
        <NotLoaded
          what={
            links.isFetchNextPageError
              ? "More pages that link here could not be loaded."
              : "This list could not be brought up to date."
          }
          onRetry={() =>
            void (links.isFetchNextPageError ? links.fetchNextPage() : links.refetch())
          }
        />
      )}
      {links.hasNextPage && !failed && (
        <Button
          size="sm"
          variant="ghost"
          className="mt-1"
          loading={links.isFetchingNextPage}
          onClick={() => void showMore(list.current, () => links.fetchNextPage())}
        >
          Show more
        </Button>
      )}
    </section>
  );
}
