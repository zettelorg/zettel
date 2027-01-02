import { useQuery, useQueryClient } from "@tanstack/react-query";

import { messageAt } from "@/api/form-problem";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { AdminUser, LeftWorkspace, WorkspaceAfter } from "@/api/types";
import {
  FormDialog,
  LoadFailure,
  problemIn,
  refusals,
  settle,
  useChange,
} from "@/features/settings";
import { Spinner } from "@/ui";

const known = refusals(
  [
    "last_owner",
    "They are the only owner of a workspace that others are in. Somebody there has to be made an owner first.",
  ],
  ["last_admin", "This server needs at least one admin who can sign in."],
  ["conflict", "This is your own account. Delete it under Your account."],
);

/** What is said of the workspaces with each fate. The server leaves out those that go on. */
const fates: Record<WorkspaceAfter, string> = {
  stays: "Goes on without them:",
  goes: "Nobody else is in it, so it is gone for good after 30 days:",
  needs_owner:
    "They are its only owner, and others are in it. Somebody there has to be made an owner first. Once the account is disabled, an admin of the workspace can do that:",
};

const order: readonly WorkspaceAfter[] = ["needs_owner", "goes", "stays"];

function Left({ workspaces }: { workspaces: readonly LeftWorkspace[] }) {
  return order.map((fate) => {
    const names = workspaces.filter(({ after }) => after === fate).map(({ name }) => name);
    if (names.length === 0) return null;
    return (
      <p key={fate} className="text-sm wrap-anywhere text-ink-muted">
        {fates[fate]} <strong className="font-semibold text-ink">{names.join(", ")}</strong>
      </p>
    );
  });
}

export interface DeleteUserDialogProps {
  user: AdminUser;
  onClose: () => void;
}

/** Asks before the account of somebody else is deleted, and says what can be taken back instead. */
export function DeleteUserDialog({ user, onClose }: DeleteUserDialogProps) {
  const { id, display_name: name, account } = user;
  const client = useQueryClient();
  const deletion = useQuery({
    queryKey: keys.userDeletion(id),
    queryFn: ({ signal }) =>
      request("GET /api/admin/users/{user_id}/deletion", { path: { user_id: id } }, signal),
    staleTime: 0,
  });
  const remove = useChange({
    send: () => request("DELETE /api/admin/users/{user_id}", { path: { user_id: id } }),
    notDone: () => `The account of ${name} was not deleted.`,
    unknown: () => `We don't know if the account of ${name} was deleted.`,
    known: () => known,
    done: onClose,
    settled: (_nothing, error) =>
      settle(client, error, keys.adminUsers, ...(error === null ? [] : [keys.userDeletion(id)])),
  });
  const workspaces = deletion.data?.workspaces;
  const instead =
    account.status === "enabled" ? " If you may want it back, disable it instead." : "";
  return (
    <FormDialog
      tone="danger"
      title={`Delete the account of ${name}?`}
      description={`This cannot be undone.${instead} ${name} is signed out everywhere at once, and their name and email address are erased. What they wrote in shared spaces stays, and is by “Deleted person” from then on. Their private pages go to the trash, and are gone for good after 30 days. Those that they shared with somebody stay. They cannot save their pages any more: ask them to make an export first.`}
      submitLabel="Delete account"
      pending={remove.isPending}
      ready={workspaces?.every(({ after }) => after !== "needs_owner") ?? false}
      error={messageAt(
        problemIn(remove.error, { inputs: {}, unknown: remove.lost }, known),
        "form",
      )}
      onSubmit={() => remove.mutate(undefined)}
      onClose={onClose}
    >
      {deletion.isPending && <Spinner label="Loading their workspaces" />}
      {deletion.isError && workspaces === undefined && (
        <LoadFailure
          what="their workspaces"
          error={deletion.error}
          onRetry={() => void deletion.refetch()}
          retrying={deletion.isFetching}
        />
      )}
      {workspaces !== undefined && <Left workspaces={workspaces} />}
    </FormDialog>
  );
}
