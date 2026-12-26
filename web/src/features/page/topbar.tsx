import { useQuery } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import { Ellipsis } from "lucide-react";

import type { PageNode } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { pageRef, spacesQuery, useTree } from "@/features/tree";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { IconButton, Menu, MenuItem } from "@/ui";

import { crumbsAbove, trail, type Crumb } from "./crumbs";
import { shownName } from "./names";

/** How many steps above the page are drawn where the sidebar is a column. */
const ROOM = 3;

const step = "flex min-w-0 items-center gap-0.5";
/** As tall as a button, so that a finger hits it where the pointer is one. */
const name = "flex h-control max-w-44 min-w-0 items-center rounded-sm px-1.5";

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
          <bdi className="truncate">{crumb.name}</bdi>
        </span>
      ) : (
        <Link
          to="/w/$slug/p/$pageRef"
          params={{ slug, pageRef: pageRef(crumb.page) }}
          className={`${name} hover:bg-hover hover:text-ink`}
        >
          <bdi className="truncate">{crumb.name}</bdi>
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
  const ancestors = tree.status === "ready" ? tree.tree.ancestors(node.id) : [];
  const above = crumbsAbove(ancestors, ancestors[0] ?? node, spaces, me);
  const { first, hidden, last } = trail(above, narrow ? 0 : ROOM);
  return (
    <nav aria-label="Breadcrumb" className="min-w-0 flex-1">
      <ol className="flex min-w-0 items-center gap-0.5 text-sm text-ink-muted">
        {first.map((crumb) => (
          <Step key={crumb.key} crumb={crumb} slug={slug} />
        ))}
        <Folded crumbs={hidden} slug={slug} />
        {last.map((crumb) => (
          <Step key={crumb.key} crumb={crumb} slug={slug} />
        ))}
        <li aria-current="page" className="min-w-12 flex-1 truncate px-1.5 font-medium text-ink">
          <bdi>{shownName(node.title)}</bdi>
        </li>
      </ol>
    </nav>
  );
}
