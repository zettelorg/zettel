import { useQueryClient } from "@tanstack/react-query";
import { Globe, UsersRound } from "lucide-react";
import { useState } from "react";

import type { PageId, WorkspaceRole } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { later } from "@/lib/later";
import { Button, Icon, NoDialog } from "@/ui";

import { groupsQuery, membersQuery, pageAccessQuery, pageQuery } from "./queries";

const dialog = () => import("./share-dialog");
const useDialog = later(dialog);

interface Sharing {
  page: PageId;
}

export interface ShareButtonProps extends Sharing {
  /**
   * Whether a public link shows the page. On a narrow screen the bar has no room for a mark of
   * its own beside the button, so the button carries the globe there.
   */
  isPublic: boolean;
}

export interface SharingDialogProps extends Sharing {
  onClose: () => void;
}

/** Whether somebody is offered the sharing of pages at all: a guest is not. */
export const offersSharing = (role: WorkspaceRole): boolean => role !== "guest";

/**
 * The dialog without its button, open, for whoever offers sharing some other way, as the menu of
 * a page in the sidebar does. Its code is fetched when it is first shown. Not to be offered to a
 * guest.
 */
export function SharingDialog({ page, onClose }: SharingDialogProps) {
  const code = useDialog();
  if (code.is === "here") return <code.parts.ShareDialog page={page} onClose={onClose} />;
  return code.is === "lost" ? <NoDialog what="Sharing" onClose={onClose} /> : null;
}

/**
 * Opens the dialog that says who can open a page, and lets somebody with full access change it.
 * A guest gets no button: who a page is shared with is not for them to see. For another page it
 * starts anew, closed: a dialog that stayed open across a navigation would carry what was typed
 * and ticked for one page over to the next.
 */
export function ShareButton({ page, isPublic }: ShareButtonProps) {
  return <Share key={page} page={page} isPublic={isPublic} />;
}

/** The picture on the button: people, and on a narrow screen a globe for a page that is public. */
function Picture({ isPublic }: Pick<ShareButtonProps, "isPublic">) {
  if (!isPublic) return <Icon icon={UsersRound} />;
  return (
    <>
      <Icon icon={Globe} className="shell:hidden" />
      <Icon icon={UsersRound} className="max-shell:hidden" />
    </>
  );
}

function Share({ page, isPublic }: ShareButtonProps) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  if (!offersSharing(workspace.role)) return null;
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
        iconStart={<Picture isPublic={isPublic} />}
        onClick={() => setOpen(true)}
        onMouseEnter={prepare}
        onFocus={prepare}
        onTouchStart={prepare}
      >
        Share
      </Button>
      {open && <SharingDialog page={page} onClose={() => setOpen(false)} />}
    </>
  );
}
