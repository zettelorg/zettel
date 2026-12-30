import { useQuery } from "@tanstack/react-query";

import { errorMessage } from "@/api/errors";
import { sayGrant, type Grant } from "@/api/grant";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Space, SpaceSharing } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { refusals } from "@/features/settings";
import {
  atLeastLevel,
  GrantEditor,
  isOutOfDate,
  OutOfDate,
  spaceAccessQuery,
  useDirectory,
  useGrants,
  type Asked,
} from "@/features/sharing";
import { Button, Callout, Dialog, DialogClose, FormError, Spinner } from "@/ui";

const grantRefusals = refusals([
  "last_full_access",
  "Somebody has to keep full access to this space. Give full access to someone else first.",
]);

interface ListProps {
  space: Space;
  sharing: SpaceSharing;
  /** The request behind `sharing`, which says whether it is what the server said last. */
  access: Asked;
}

function Sharing({ space, sharing, access }: ListProps) {
  const me = useMe();
  const workspace = useWorkspace();
  const { id } = workspace;
  const people = useDirectory();
  // What the reader may do is said with the list, which is newer than the row that opened this.
  const mayChange = atLeastLevel(sharing.mine.level, "full");
  const grants = useGrants({
    send: (grant: Grant) =>
      request("PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access", {
        path: { workspace_id: id, space_id: space.id },
        body: sayGrant(grant),
      }),
    // The reader's own level in the space is in the list of spaces.
    lists: [keys.spaceAccess(id, space.id), keys.spaces(id)],
    known: grantRefusals,
  });
  return (
    <>
      <OutOfDate query={access} what="Who can open this space" />
      <GrantEditor
        label="Who can open this space"
        place={{
          name: "this space",
          reach: " and the pages in it",
          added: "Added to this space",
          workspace: workspace.name,
        }}
        lines={sharing.entries}
        people={people}
        me={me.user_id}
        mine={sharing.mine}
        grants={grants}
        editable={mayChange && !isOutOfDate(access)}
        removeLabel="Remove from this space"
      >
        {!mayChange && (
          <Callout>Only people with full access to this space can change who can open it.</Callout>
        )}
      </GrantEditor>
    </>
  );
}

export interface SpaceAccessDialogProps {
  space: Space;
  onClose: () => void;
}

function Body({ space }: Pick<SpaceAccessDialogProps, "space">) {
  const { id } = useWorkspace();
  const access = useQuery(spaceAccessQuery(id, space.id));
  if (access.data !== undefined) {
    return <Sharing space={space} sharing={access.data} access={access} />;
  }
  if (access.error === null) {
    return <Spinner label="Loading who can open this space" className="mx-auto my-6" />;
  }
  // Not an empty list: who can open the space is not known, so nothing is offered either.
  return (
    <div className="flex flex-col items-start gap-3">
      <FormError>Could not load who can open this space. {errorMessage(access.error)}</FormError>
      <Button onClick={() => void access.refetch()} loading={access.isRefetching}>
        Try again
      </Button>
    </div>
  );
}

/** Who can open a space, and with which level. With full access to it, the place to change that. */
export function SpaceAccessDialog({ space, onClose }: SpaceAccessDialogProps) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={<span className="wrap-anywhere">Who can open “{space.name}”</span>}
      description="Whoever is listed here can open every page in this space, except pages that are restricted."
      footer={
        <DialogClose>
          <Button variant="primary">Done</Button>
        </DialogClose>
      }
    >
      <Body space={space} />
    </Dialog>
  );
}
