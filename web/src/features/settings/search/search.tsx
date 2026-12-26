import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { IndexState, SearchIndexInfo } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Skeleton } from "@/ui";

import { Only } from "../only";
import { SettingsPage } from "../shared/frame";
import { LoadFailure } from "../shared/list";
import { When } from "../shared/time";

/** How often the server is asked how far an index is that is being built. */
const POLL_MS = 2000;

const number = new Intl.NumberFormat("en", { maximumFractionDigits: 1 });

/** How large the index is on the server's disk, in the unit that reads best. */
export function sizeWords(kib: number): string {
  if (kib <= 0) return "Empty";
  if (kib < 1024) return `${number.format(kib)} kB`;
  const mib = kib / 1024;
  return mib < 1024 ? `${number.format(mib)} MB` : `${number.format(mib / 1024)} GB`;
}

function stateWords(state: IndexState): string {
  switch (state.index) {
    case "ready":
      return "Ready";
    case "building":
      return `Being built: ${state.percent}% read. Until it is ready, a search may miss pages.`;
  }
}

/** One thing that is said of the index, and what is said of it. */
function Fact({ what, children }: { what: string; children: ReactNode }) {
  return (
    <div role="listitem" className="col-span-2 grid grid-cols-subgrid">
      <dt className="font-medium text-ink">{what}</dt>
      <dd className="text-pretty text-ink-muted">{children}</dd>
    </div>
  );
}

/**
 * The state of the index, when it was last written and how large it is. Not how many pages are
 * in it: that would count pages that an admin cannot open.
 */
function Facts({ info }: { info: SearchIndexInfo }) {
  return (
    <dl
      role="list"
      aria-label="The search index"
      className="grid max-w-[64ch] grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm"
    >
      <Fact what="State">{stateWords(info.state)}</Fact>
      <Fact what="Last written">
        {info.written_at === null ? (
          "Not since the server was started"
        ) : (
          <When at={info.written_at} form="relative" />
        )}
      </Fact>
      <Fact what="Size">{sizeWords(info.size_kib)}</Fact>
    </dl>
  );
}

function Index() {
  const { id, name } = useWorkspace();
  const index = useQuery({
    queryKey: keys.searchState(id),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/search/state",
        { path: { workspace_id: id } },
        signal,
      ),
    // Only an index that is being built changes by itself.
    refetchInterval: ({ state }) => (state.data?.state.index === "building" ? POLL_MS : false),
    // The page says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
  return (
    <SettingsPage
      title="Search index"
      description={`What a search in ${name} looks through. The server keeps it up to date by itself, and builds it anew when it has to.`}
    >
      {index.data !== undefined && <Facts info={index.data} />}
      {index.data === undefined && index.error === null && (
        <div role="status" aria-label="Loading the search index" aria-busy="true">
          <Skeleton className="w-56" />
          <Skeleton className="mt-3 w-72" />
          <Skeleton className="mt-3 w-40" />
        </div>
      )}
      {index.data === undefined && index.error !== null && (
        <LoadFailure
          what="the search index"
          error={index.error}
          onRetry={() => void index.refetch()}
          retrying={index.isRefetching}
        />
      )}
    </SettingsPage>
  );
}

/** What search reads from, for the admins and owners of a workspace. */
export function SearchIndexPage() {
  return (
    <Only
      page="search"
      title="Search index"
      what="its search index"
      next="Ask one of them if a search misses a page."
    >
      <Index />
    </Only>
  );
}
