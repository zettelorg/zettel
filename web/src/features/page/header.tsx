import type { PageNode } from "@/api/types";
import { When } from "@/features/settings";
import { atLeastLevel, levelNames } from "@/features/sharing";
import { PageHeading } from "@/lib/page-heading";

import { PageIcon } from "./icon/page-icon";
import { shownName } from "./names";
import { TitleField } from "./title-field";

export interface PageHeaderProps {
  node: PageNode;
  /** Whether the reader may change the title and the icon: not on a page in the trash. */
  editable: boolean;
}

/**
 * The head of a page: its icon, its title, and when it was last edited. All of it is in the tree
 * already, so it is drawn before the page's own answer is there.
 */
export function PageHeader({ node, editable }: PageHeaderProps) {
  return (
    <header>
      <PageIcon node={node} editable={editable} />
      {editable ? (
        <TitleField page={node.id} title={node.title} />
      ) : (
        <PageHeading title={shownName(node.title)} place={node.id} size="page">
          <span dir="auto" className="wrap-anywhere">
            {shownName(node.title)}
          </span>
        </PageHeading>
      )}
      <p className="mt-2.5 text-sm text-ink-muted">
        Edited <When at={node.updated_at} form="relative" />
        {/* Why the title cannot be typed over, for a reader who may never do that. */}
        {!atLeastLevel(node.level, "edit") && ` · You ${levelNames[node.level].toLowerCase()}`}
      </p>
    </header>
  );
}
