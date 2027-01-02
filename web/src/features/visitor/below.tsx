import { infiniteQueryOptions, useInfiniteQuery } from "@tanstack/react-query";
import { FileText, Table2 } from "lucide-react";
import type { ReactNode } from "react";

import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { PageId, PublicLinkSecret, PublicPageRef } from "@/api/types";
import { Button, Icon } from "@/ui";

import { hrefOf } from "./address";
import { keys, nameOf, S } from "./queries";

/** Nothing comes before the first pages. */
const fromTheTop = (): PageId | null => null;

/** The pages directly below a page, in their order, in parts. Only for a link that shows them. */
const belowQuery = (secret: PublicLinkSecret, page_id: PageId) =>
  infiniteQueryOptions({
    queryKey: keys.below(page_id),
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${S}/pages/{page_id}/below`,
        { path: { secret, page_id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheTop(),
    getNextPageParam: nextPart,
    select: joined,
  });

function Glyph({ icon, kind }: Pick<PublicPageRef, "icon" | "kind">) {
  if (icon === null) {
    return <Icon icon={kind === "database" ? Table2 : FileText} className="text-ink-faint" />;
  }
  return (
    <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center leading-none">
      {icon}
    </span>
  );
}

export interface BelowProps {
  secret: PublicLinkSecret;
  page: PageId;
  /** What is said where there is nothing to list, on a page without a text. */
  orElse: ReactNode;
}

/** The pages directly below, as a way to go on. Nothing is drawn where there are none. */
export function Below({ secret, page, orElse }: BelowProps) {
  const below = useInfiniteQuery(belowQuery(secret, page));
  const pages = below.data ?? [];
  if (below.isLoadingError) {
    return (
      <div role="alert" className="mt-8 text-sm">
        <p className="mb-3">The pages inside could not be loaded.</p>
        <Button loading={below.isFetching} onClick={() => void below.refetch()}>
          Try again
        </Button>
      </div>
    );
  }
  if (pages.length === 0) return below.data === undefined ? null : orElse;
  return (
    <nav aria-labelledby="pages-inside" className="mt-8 border-t border-line pt-5">
      <h2 id="pages-inside" className="mb-1.5 text-xs font-semibold text-ink-faint">
        Pages inside
      </h2>
      <ul>
        {pages.map((one) => (
          <li key={one.page_id}>
            <a
              href={hrefOf(secret, one.page_id)}
              className="-mx-1.5 flex min-h-row items-center gap-2 rounded-sm px-1.5 py-1 text-base hover:bg-hover"
            >
              <Glyph {...one} />
              <span
                dir="auto"
                className={`min-w-0 flex-1 truncate ${one.title === "" ? "text-ink-faint" : ""}`}
              >
                {nameOf(one)}
              </span>
            </a>
          </li>
        ))}
      </ul>
      {below.hasNextPage && (
        <Button
          size="sm"
          className="mt-3"
          loading={below.isFetchingNextPage}
          onClick={() => void below.fetchNextPage()}
        >
          Show more pages
        </Button>
      )}
    </nav>
  );
}
