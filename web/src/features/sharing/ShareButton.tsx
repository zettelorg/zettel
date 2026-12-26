import { useQueryClient } from "@tanstack/react-query";
import { UsersRound } from "lucide-react";
import { lazy, Suspense, useState } from "react";

import type { PageId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, Icon } from "@/ui";

import { groupsQuery, membersQuery, pageAccessQuery, pageQuery } from "./queries";

const dialog = () => import("./share-dialog");
const ShareDialog = lazy(async () => ({ default: (await dialog()).ShareDialog }));

export interface ShareButtonProps {
  page: PageId;
}

/**
 * Opens the dialog that says who can open a page, and lets somebody with full access change it.
 * A guest gets no button: who a page is shared with is not for them to see.
 */
export function ShareButton({ page }: ShareButtonProps) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  if (workspace.role === "guest") return null;
  // Pointing at the button is the moment to fetch: the code and the four lists, all at once.
  const prepare = () => {
    void dialog().catch(() => undefined);
    void client.prefetchQuery(pageQuery(workspace.id, page));
    void client.prefetchQuery(pageAccessQuery(workspace.id, page));
    void client.prefetchQuery(membersQuery(workspace.id));
    void client.prefetchQuery(groupsQuery(workspace.id));
  };
  return (
    <>
      <Button
        iconStart={<Icon icon={UsersRound} />}
        onClick={() => setOpen(true)}
        onMouseEnter={prepare}
        onFocus={prepare}
        onTouchStart={prepare}
      >
        Share
      </Button>
      {open && (
        <Suspense>
          <ShareDialog page={page} onClose={() => setOpen(false)} />
        </Suspense>
      )}
    </>
  );
}
