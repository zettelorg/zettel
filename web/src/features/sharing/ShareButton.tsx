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
  /**
   * A public link was made, changed or ended in the dialog: this page and the pages below it are
   * public now, or no longer. Nothing announces that, so whoever marks pages asks for them again.
   */
  onReachChange: () => void;
}

export interface SharingDialogProps extends ShareButtonProps {
  onClose: () => void;
}

/**
 * The dialog without its button, open, for whoever offers sharing some other way, as the menu of
 * a page in the sidebar does. Its code is fetched when it is first shown. Not to be offered to a
 * guest.
 */
export function SharingDialog({ page, onReachChange, onClose }: SharingDialogProps) {
  return (
    <Suspense>
      <ShareDialog page={page} onReachChange={onReachChange} onClose={onClose} />
    </Suspense>
  );
}

/**
 * Opens the dialog that says who can open a page, and lets somebody with full access change it.
 * A guest gets no button: who a page is shared with is not for them to see. For another page it
 * starts anew, closed: a dialog that stayed open across a navigation would carry what was typed
 * and ticked for one page over to the next.
 */
export function ShareButton({ page, onReachChange }: ShareButtonProps) {
  return <Share key={page} page={page} onReachChange={onReachChange} />;
}

function Share({ page, onReachChange }: ShareButtonProps) {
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
        <SharingDialog page={page} onReachChange={onReachChange} onClose={() => setOpen(false)} />
      )}
    </>
  );
}
