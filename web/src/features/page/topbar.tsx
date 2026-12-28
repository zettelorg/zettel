import { useQuery } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import { Ellipsis, Globe } from "lucide-react";

import type { PageNode } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { pageRef, PUBLIC, PUBLIC_MEANS, spacesQuery, useTree } from "@/features/tree";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Badge, cx, Icon, IconButton, Menu, MenuItem } from "@/ui";

import { crumbsAbove, trail, type Crumb } from "./crumbs";
import { shownName } from "./names";

/**
 * How many steps above the page are drawn: none where the sidebar is a drawer, the nearest one
 * next to a sidebar in a window of middling width, and three where there is room.
 */
const MIDDLING_QUERY = "(width < 1000px)";
const room = (narrow: boolean, middling: boolean) => (narrow ? 0 : middling ? 1 : 3);

const step = "flex min-w-0 items-center gap-0.5";
/** As tall as a button, so that a finger hits it where the pointer is one. */
const name = "flex h-control max-w-44 min-w-0 items-center rounded-sm px-1.5";

/**
 * A name that is cut off at its end when there is no room for all of it. Which end that is
 * depends on the way its script runs, so the direction is set here, where the cutting is done:
 * set further out, a right-to-left title would lose its beginning.
 */
function Name({ text, className = "" }: { text: string; className?: string }) {
  return (
    <span dir="auto" className={`min-w-0 truncate ${className}`}>
      {text}
    </span>
  );
}

function Divider() {
  return (
    <span aria-hidden="true" className="text-ink-faint">
      /
    </span>
  );
}

function Step({ crumb, slug }: { crumb: Crumb; slug: string }) {
  return (
    <li className={step}>
      {crumb.page === null ? (
        <span className={name}>
          <Name text={crumb.name} />
        </span>
      ) : (
        <Link
          to="/w/$slug/p/$pageRef"
          params={{ slug, pageRef: pageRef(crumb.page) }}
          className={`${name} hover:bg-hover hover:text-ink`}
        >
          <Name text={crumb.name} />
        </Link>
      )}
      <Divider />
    </li>
  );
}

/** The steps that have no room, behind one button. A space is listed, and leads nowhere. */
function Folded({ crumbs, slug }: { crumbs: readonly Crumb[]; slug: string }) {
  const router = useRouter();
  if (crumbs.length === 0) return null;
  return (
    <li className={step}>
      <Menu trigger={<IconButton icon={Ellipsis} label="Pages above this one" size="sm" />}>
        {crumbs.map(({ key, name: text, page }) => (
          <MenuItem
            key={key}
            disabled={page === null}
            onClick={() => {
              if (page === null) return;
              void router.navigate({
                to: "/w/$slug/p/$pageRef",
                params: { slug, pageRef: pageRef(page) },
              });
            }}
          >
            <bdi>{text}</bdi>
          </MenuItem>
        ))}
      </Menu>
      <Divider />
    </li>
  );
}

/**
 * Where a page is: its space, the pages above it, and the page itself. Of a page whose place the
 * reader may not know, only the page. Where room is short the middle is folded behind a button,
 * and on a narrow screen everything above the page is.
 */
export function Breadcrumbs({ node }: { node: PageNode }) {
  const { id, slug } = useWorkspace();
  const me = useMe().user_id;
  const tree = useTree();
  // The tree keeps the spaces in the cache next to itself, and nobody asks for them from here.
  const spaces = useQuery({ ...spacesQuery(id), enabled: false }).data ?? [];
  const narrow = useMediaQuery(NARROW_QUERY);
  const middling = useMediaQuery(MIDDLING_QUERY);
  const ancestors = tree.status === "ready" ? tree.tree.ancestors(node.id) : [];
  const above = crumbsAbove(ancestors, ancestors[0] ?? node, spaces, me);
  const { first, hidden, last } = trail(above, room(narrow, middling));
  return (
    // What has no room is cut off, and never drawn over what stands beside it in the top bar.
    <nav aria-label="Breadcrumb" className="min-w-0 flex-1 overflow-hidden">
      <ol className="flex min-w-0 items-center gap-0.5 text-sm text-ink-muted">
        {first.map((crumb) => (
          <Step key={crumb.key} crumb={crumb} slug={slug} />
        ))}
        <Folded crumbs={hidden} slug={slug} />
        {last.map((crumb) => (
          <Step key={crumb.key} crumb={crumb} slug={slug} />
        ))}
        {/* The page itself gives way last: what is above it is cut short first. */}
        <li aria-current="page" className="flex max-w-[60%] min-w-12 shrink-0 px-1.5">
          <Name text={shownName(node.title)} className="font-medium text-ink" />
        </li>
      </ol>
    </nav>
  );
}

/**
 * Says in the top bar that a public link shows this page: its own, or that of a page above it.
 * Where room is short, the word is left to screen readers and the globe stands for it. Beside
 * the Share button there is no room for a second globe either: the button carries it there, and
 * all of this is for screen readers.
 */
export function PublicBadge({ besideShare }: { besideShare: boolean }) {
  return (
    <Badge
      tone="neutral"
      title={PUBLIC_MEANS}
      className={cx("shrink-0 gap-1", besideShare && "max-shell:sr-only")}
    >
      <Icon icon={Globe} size="xs" />
      <span className="sr-only shell:not-sr-only">{PUBLIC}</span>
    </Badge>
  );
}
