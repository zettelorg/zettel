import { useQuery } from "@tanstack/react-query";

import { errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { SetGrant, Space, SpaceSharing } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { refusals, said } from "@/features/settings";
import {
  AccessLines,
  AddPeople,
  atLeastLevel,
  grantEditing,
  spaceAccessQuery,
  spaceLine,
  useDirectory,
  useGrants,
} from "@/features/sharing";
import { Button, Callout, Dialog, DialogClose, FormError, Spinner } from "@/ui";

const grantRefusals = refusals([
  "last_full_access",
  "Somebody has to keep full access to this space. Give full access to someone else first.",
]);

interface ListProps {
  space: Space;
  sharing: SpaceSharing;
}

function Sharing({ space, sharing }: ListProps) {
  const me = useMe();
  const { id } = useWorkspace();
  const people = useDirectory();
  const mayChange = atLeastLevel(space.level, "full");
  const grants = useGrants({
    send: (grant: SetGrant) =>
      request("PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access", {
        path: { workspace_id: id, space_id: space.id },
        body: grant,
      }),
    // The reader's own level in the space is in the list of spaces.
    lists: [keys.spaceAccess(id, space.id), keys.spaces(id)],
  });
  const lines = sharing.entries.map(spaceLine);
  const { taken, editing, add } = grantEditing(lines, grants, {
    removeLabel: "Remove from this space",
    why: (error) => said(error, grantRefusals),
  });
  return (
    <div className="flex flex-col gap-4">
      {mayChange ? (
        <AddPeople
          people={people}
          taken={taken}
          attempts={grants.attempts}
          onAdd={add}
          explain={(error) => said(error, grantRefusals)}
        />
      ) : (
        <Callout>Only people with full access to this space can change who can open it.</Callout>
      )}
      <AccessLines
        label="Who can open this space"
        lines={lines}
        directory={people.directory}
        me={me.user_id}
        editing={mayChange ? editing : null}
      />
    </div>
  );
}

export interface SpaceAccessDialogProps {
  space: Space;
  onClose: () => void;
}

function Body({ space }: Pick<SpaceAccessDialogProps, "space">) {
  const { id } = useWorkspace();
  const access = useQuery(spaceAccessQuery(id, space.id));
  if (access.data !== undefined) return <Sharing space={space} sharing={access.data} />;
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
