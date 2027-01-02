import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, Globe } from "lucide-react";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";

import { errorCode } from "@/api/errors";
import type { PageId, PublicLinkSecret, PublicPage, PublicPageRef } from "@/api/types";
import { Blocks, fetchedLater } from "@/features/blocks";
import { AppIcon } from "@/lib/app-icon/AppIcon";
import { headingLook } from "@/lib/page-heading";
import { Button, Icon, Skeleton } from "@/ui";

import { focusStill } from "@/lib/focus";
import { hrefOf } from "./address";
import { Gone, NoPage, Trouble, useWindowTitle } from "./notices";
import type { BelowProps } from "./below";
import { useDatabaseParts } from "./database-parts";
import { nameOf, pageQuery } from "./queries";
import { sourcesOf } from "./sources";

/** The column of a page: as wide as a line of text reads well, as in the app. */
const column = "mx-auto w-full max-w-[calc(var(--measure)+2*var(--page-gutter))] px-gutter";

/**
 * How far down the bar of this page reaches. The head of a block that shows something stays in
 * sight while the page is scrolled, and stops below the bar.
 */
const belowBar: CSSProperties & { "--shown-head-top": string } = {
  "--shown-head-top": "calc(var(--topbar-h) + var(--safe-top) + 1px)",
};

const step = "flex h-control min-w-0 items-center rounded-sm px-1.5 hover:bg-hover hover:text-ink";

interface WhereProps {
  secret: PublicLinkSecret;
  /** From the page that the link was made for down to the one above this page. */
  path: readonly PublicPageRef[];
  /** The page that is read. */
  page: Pick<PublicPageRef, "title">;
}

/**
 * Where the page is in what the link shows: every page above it as a way back up, and its own
 * name, for whoever has scrolled the heading away. Where room is short, only the nearest page
 * above, as a way back.
 */
function Where({ secret, path, page }: WhereProps) {
  // The first page of a link is at the address of the link itself.
  const hrefAt = (at: number, { page_id }: PublicPageRef) =>
    hrefOf(secret, at === 0 ? null : page_id);
  return (
    <div className="flex min-w-0 flex-1 items-center gap-0.5 overflow-hidden text-sm text-ink-muted">
      {path.length > 0 && (
        <nav aria-label="Pages above this one" className="min-w-0">
          <ol className="flex min-w-0 items-center gap-0.5">
            {path.map((above, at) => (
              <li
                key={above.page_id}
                // On a narrow screen only the last step is drawn, with an arrow that says "back".
                className={`min-w-0 items-center gap-0.5 ${at === path.length - 1 ? "flex" : "hidden shell:flex"}`}
              >
                <a href={hrefAt(at, above)} className={step}>
                  <Icon icon={ChevronLeft} size="sm" className="mr-0.5 shell:hidden" />
                  <span dir="auto" className="max-w-44 truncate">
                    {nameOf(above)}
                  </span>
                </a>
                <span aria-hidden="true" className="hidden text-ink-faint shell:inline">
                  /
                </span>
              </li>
            ))}
          </ol>
        </nav>
      )}
      {/* The heading of the page says the same to a screen reader, once. */}
      <span
        aria-hidden="true"
        dir="auto"
        className="hidden min-w-12 truncate px-1.5 font-medium text-ink shell:block"
      >
        {nameOf(page)}
      </span>
    </div>
  );
}

/** The bar above the page: where it is in what was shared, and that it is public. */
function Bar({ secret, path, page }: WhereProps) {
  return (
    <header className="sticky top-0 z-10 border-b border-line bg-canvas pt-(--safe-top)">
      <div className="flex h-(--topbar-h) items-center gap-3 px-3 shell:px-4">
        <Where secret={secret} path={path} page={page} />
        <p className="flex shrink-0 items-center gap-1.5 text-xs text-ink-muted">
          <Icon icon={Globe} size="sm" />
          Public page
        </p>
      </div>
    </header>
  );
}

/** Said of a page without a text, once it is known that nothing else is on it. */
const nothing = <p className="text-base text-ink-muted">Nothing is written on this page.</p>;

const useBelow = fetchedLater(() => import("./below"));

/** The pages inside, once what lists them is here. It is a file of its own, for a link that shows more than its page. */
function Inside(part: BelowProps) {
  const list = useBelow(true);
  if (typeof list === "object") return <list.Below {...part} />;
  return list === "coming" ? null : (
    <div role="alert" className="mt-8 text-sm">
      <p className="mb-3">The pages inside could not be loaded.</p>
      <Button onClick={() => window.location.reload()}>Try again</Button>
    </div>
  );
}

/**
 * Whose words these are, before any of them. A page here can say anything, also that it is this
 * site speaking and that the reader has to sign in again: it is not, and they have not.
 */
function Whose() {
  return (
    <p className="mb-6 text-xs text-pretty text-ink-muted">
      Somebody shared this page by a link. They wrote it, not this site.
    </p>
  );
}

/** What this is, for somebody who was sent an address and nothing else. */
function Foot() {
  return (
    <footer className="mt-auto border-t border-line">
      <div className={`${column} flex items-start gap-3 py-6 pb-[max(1.5rem,var(--safe-bottom))]`}>
        <AppIcon label="Zettel" />
        <p className="min-w-0 text-xs text-pretty text-ink-muted">
          This page is shared from Zettel by a public link. Anybody who has its address can read it,
          without an account. Nobody can change it from here.
        </p>
      </div>
    </footer>
  );
}

interface HeadProps {
  page: PublicPageRef;
  arrived: boolean;
}

/** The icon and the title. Somebody who followed a link to this page is told where they are, and Tab goes on from there. */
function Head({ page, arrived }: HeadProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (arrived) focusStill(heading.current);
  }, [arrived]);
  return (
    <header className="mb-6">
      {page.icon !== null && (
        <div
          aria-hidden="true"
          className="mb-3 -ml-1.5 grid size-11 place-items-center text-[2rem] leading-none"
        >
          {page.icon}
        </div>
      )}
      <h1 ref={heading} tabIndex={-1} className={headingLook("page")}>
        <span dir="auto" className="wrap-anywhere">
          {nameOf(page)}
        </span>
      </h1>
    </header>
  );
}

interface ShownProps {
  secret: PublicLinkSecret;
  shown: PublicPage;
  /** Whether the visitor came here from another page of the link, and not by loading it. */
  arrived: boolean;
}

function Shown({ secret, shown, arrived }: ShownProps) {
  const { page, path, blocks, shows, database, values } = shown;
  useWindowTitle(nameOf(page));
  // Of this page, for as long as it is read: another one begins with none.
  const [playing] = useState(() => ({}));
  const sources = useMemo(() => sourcesOf(secret, shown, playing), [secret, shown, playing]);
  const fetched = useDatabaseParts(database !== null || values.length > 0);
  const parts = typeof fetched === "object" ? fetched : null;
  // A database has no text as a rule, and is not empty: what is in it is listed below.
  const isEmpty = blocks.length === 0 && database === null;
  return (
    <>
      <Bar secret={secret} path={path} page={page} />
      <main className={`${column} pt-6 pb-16 shell:pt-10`} style={belowBar}>
        <Whose />
        <article>
          <Head page={page} arrived={arrived} />
          {parts !== null && values.length > 0 && (
            <parts.RowValues secret={secret} values={values} />
          )}
          {blocks.length > 0 && <Blocks blocks={blocks} sources={sources} />}
          {isEmpty && shows === "page" && nothing}
        </article>
        {database !== null && parts !== null ? (
          <parts.ShownDatabase secret={secret} page={page.page_id} database={database} />
        ) : (
          // The list does not stand in for a table that is still on its way.
          shows !== "page" &&
          (database === null || fetched === "none") && (
            <Inside secret={secret} page={page.page_id} orElse={isEmpty ? nothing : null} />
          )
        )}
      </main>
      <Foot />
    </>
  );
}

/** In place of a page that is on its way. Drawn only when that takes a moment. */
function Waiting() {
  return (
    <main
      role="status"
      aria-label="Loading the page"
      aria-busy="true"
      className={`${column} flex flex-1 flex-col gap-4 pt-8 shell:pt-14`}
    >
      <Skeleton shape="block" className="mb-2 h-10 w-3/5" />
      <Skeleton className="w-11/12" />
      <Skeleton className="w-full" />
      <Skeleton className="w-4/5" />
    </main>
  );
}

export interface ReadingProps {
  secret: PublicLinkSecret;
  /** `null`: the page that the link was made for. */
  page: PageId | null;
  /** Whether the visitor came here from another page of the link, and not by loading it. */
  arrived: boolean;
}

/**
 * A page of a public link, or what stands in its place. A link that the server no longer knows
 * takes the page away, also one that was on the screen: it ended while it was read.
 */
export function Reading({ secret, page, arrived }: ReadingProps) {
  const client = useQueryClient();
  const asked = useQuery(pageQuery(client, secret, page));
  const code = errorCode(asked.error);
  if (code === "link_invalid") return <Gone />;
  if (code === "not_found") return <NoPage secret={secret} />;
  if (asked.data !== undefined) {
    return <Shown secret={secret} shown={asked.data} arrived={arrived} />;
  }
  if (asked.error !== null) {
    return (
      <Trouble
        error={asked.error}
        onRetry={() => void asked.refetch()}
        retrying={asked.isFetching}
      />
    );
  }
  return <Waiting />;
}
