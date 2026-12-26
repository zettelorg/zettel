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
 * A guest gets no button: who a page is shared with is not for them to see. For another page it
 * starts anew, closed: a dialog that stayed open across a navigation would carry what was typed
 * and ticked for one page over to the next.
 */
export function ShareButton({ page }: ShareButtonProps) {
  return <Share key={page} page={page} />;
}

function Share({ page }: ShareButtonProps) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  if (workspace.role === "guest") return null;
  // Pointing at the button is the moment to fetch: the code and the four lists, all at once.
  // A failure here shows in the dialog, which asks again when it opens.
  const prepare = () => {
    const quiet = () => undefined;
    void dialog().catch(quiet);
    void client.query(pageQuery(workspace.id, page)).catch(quiet);
    void client.query(pageAccessQuery(workspace.id, page)).catch(quiet);
    void client.query(membersQuery(workspace.id)).catch(quiet);
    void client.query(groupsQuery(workspace.id)).catch(quiet);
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
