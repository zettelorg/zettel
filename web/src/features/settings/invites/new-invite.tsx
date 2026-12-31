import { REMAKE } from "@/api/errors";
import { messageAt } from "@/api/form-problem";
import type { InviteRole } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { useFormDraft } from "@/lib/form-draft";
import { Select, TextField } from "@/ui";

import { FormDialog } from "../shared/form-dialog";
import { lifetimeOptions, lifetimeOrder } from "../shared/lifetimes";
import { problemIn } from "../shared/refusals";
import { roleMeans, roleNames } from "../shared/roles";
import type { Secret } from "../shared/secret";
import { useCreateInvite } from "./use-invites";

const roles = ["member", "guest", "admin"] as const satisfies InviteRole[];

export interface NewInviteDialogProps {
  /** Takes the link of the invite that was made, and closes this form. */
  onCreated: (secret: Secret) => void;
  onClose: () => void;
}

/** Role, a note and how long the link works. An owner is never invited, only promoted. */
export function NewInviteDialog({ onCreated, onClose }: NewInviteDialogProps) {
  const workspace = useWorkspace();
  const draft = useFormDraft(`new-invite:${workspace.id}`, (kept) => ({
    role: kept.choice("role", roles, "member"),
    label: kept.text("label", ""),
    lifetime: kept.choice("lifetime", lifetimeOrder, "week"),
  }));
  const { role, label, lifetime } = draft.fields;
  const create = useCreateInvite(onCreated);
  const problem = problemIn(create.error, { inputs: { label: "label" }, unknown: create.lost });
  return (
    <FormDialog
      title="New invite"
      description={`Makes a link that lets one person join ${workspace.name}. Anyone who has the link can use it, once.`}
      submitLabel={create.remakes ? REMAKE : "Create invite"}
      pending={create.isPending}
      error={messageAt(problem, "form")}
      onSubmit={() => draft.storedBy(create.mutateAsync({ role, label: label.trim(), lifetime }))}
      onClose={onClose}
      draft={draft}
    >
      <Select
        label="Role"
        value={role}
        onValueChange={(next) => draft.change({ role: next })}
        options={roles.map((value) => ({ value, label: roleNames[value] }))}
        description={roleMeans[role]}
      />
      <TextField
        label="Note"
        value={label}
        onValueChange={(next) => draft.change({ label: next })}
        maxLength={100}
        autoComplete="off"
        description="Optional. Only admins see it, in the list of invites: the person's name, for example."
        error={messageAt(problem, "label")}
      />
      <Select
        label="The link works for"
        value={lifetime}
        onValueChange={(next) => draft.change({ lifetime: next })}
        options={lifetimeOptions}
      />
    </FormDialog>
  );
}
