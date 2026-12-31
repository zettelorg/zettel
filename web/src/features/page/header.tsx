import type { PageNode } from "@/api/types";
import { lastEditedBy } from "@/features/history";
import { When } from "@/features/settings";
import { atLeastLevel, levelNames } from "@/features/sharing";
import { PageHeading } from "@/lib/page-heading";
import { useMediaQuery } from "@/lib/useMediaQuery";

import { NO_ROOM_QUERY } from "./edited";

import { PageIcon } from "./icon/page-icon";
import { shownName } from "./names";
import { TitleField } from "./title-field";
import { UnsavedTitle } from "./unsaved-title";

export interface PageHeaderProps {
  node: PageNode;
  /** Whether the reader may change the title and the icon: not on a page in the trash. */
  editable: boolean;
}

/**
 * Under the title: who last edited the page and when, where the top bar has no room to say it,
 * and what a reader may do who may not change the page. Nothing where neither is to be said.
 */
function Below({ node }: { node: PageNode }) {
  const inTopBar = !useMediaQuery(NO_ROOM_QUERY);
  // Why the title cannot be typed over, for a reader who may never do that.
  const may = atLeastLevel(node.level, "edit")
    ? null
    : `You ${levelNames[node.level].toLowerCase()}`;
  if (inTopBar && may === null) return null;
  return (
    <p className="mt-2.5 text-sm text-ink-muted">
      {!inTopBar && (
        <>
          {lastEditedBy(node.edited_by)}, <When at={node.updated_at} form="relative" />
          {may !== null && " · "}
        </>
      )}
      {may}
    </p>
  );
}

/**
 * The head of a page: its icon, its title, and what is said under it. All of it is in the tree
 * already, so it is drawn before the page's own answer is there.
 */
export function PageHeader({ node, editable }: PageHeaderProps) {
  return (
    <header>
      <PageIcon node={node} editable={editable} />
      {editable ? (
        <TitleField page={node.id} title={node.title} />
      ) : (
        <>
          <PageHeading title={shownName(node.title)} place={node.id} size="page">
            <span dir="auto" className="wrap-anywhere">
              {shownName(node.title)}
            </span>
          </PageHeading>
          <UnsavedTitle key={node.id} page={node.id} title={node.title} />
        </>
      )}
      <Below node={node} />
    </header>
  );
}
